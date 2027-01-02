//! The book of linked PCs: who they are, the invite out, and when each was last seen.

use std::collections::HashMap;

use dotori_connectors::peer::Book;
use dotori_connectors::peer::Invite;
use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::hub::LinkState;
use dotori_connectors::peer::hub::Seen;
use dotori_connectors::peer::hub::SeenPeer;
use dotori_connectors::versioned::immediate;
use dotori_link::wire::Generation;
use dotori_secret::Secret;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;

use super::PcStore;
use super::REACH_OPENED;
use super::ms;
use super::seconds;

const VIA: &str = "via:";

const WINDOW: &str = "window:";

#[cfg(feature = "window")]
impl PcStore {
    /// What the owner's other PCs are called.
    pub(crate) fn other_pcs(&self) -> Vec<String> {
        self.with(Self::read_book).map_or_else(
            |_| Vec::new(),
            |book| {
                book.peers
                    .iter()
                    .filter(|peer| !peer.window)
                    .map(Peer::called)
                    .collect()
            },
        )
    }
}

impl Keep for PcStore {
    fn book(&self) -> Result<Book, String> {
        self.with(Self::read_book)
    }

    fn edit_book(&self, edit: &mut dyn FnMut(&mut Book) -> bool) -> Result<Option<Book>, String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                let mut book = Self::read_book(connection)?;
                if !edit(&mut book) {
                    return Ok(None);
                }
                Self::write_book(connection, &book)?;
                Ok(Some(book))
            })
        })
    }

    fn generation(&self) -> Result<Generation, String> {
        self.held_generation()
    }

    fn adopt(&self, generation: &Generation) -> Result<(), String> {
        self.take_generation(generation)
    }

    fn invite(&self) -> Option<Invite> {
        self.with(|connection| {
            connection
                .query_row("SELECT secret, until_ms FROM invite", [], |row| {
                    Ok(Invite {
                        secret: Secret::new(row.get(0)?),
                        until: seconds(row.get(1)?),
                    })
                })
                .optional()
        })
        .ok()
        .flatten()
    }

    fn put_invite(&self, invite: &Invite) -> Result<(), String> {
        self.with(|connection| {
            connection.execute(
                "INSERT INTO invite (only, secret, until_ms) VALUES (1, ?1, ?2) \
                 ON CONFLICT (only) DO UPDATE SET secret = excluded.secret, \
                 until_ms = excluded.until_ms",
                params![invite.secret.expose(), ms(invite.until)],
            )?;
            Ok(())
        })
    }

    fn close_invite(&self) {
        if let Err(error) = self.with(|connection| connection.execute("DELETE FROM invite", [])) {
            eprintln!("dotori: the invite stays open: {error}");
        }
    }

    fn spend_invite(&self) {
        let spent = self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute("DELETE FROM invite", [])?;
                connection.execute("DELETE FROM kept WHERE key = ?1", [REACH_OPENED])?;
                Ok(())
            })
        });
        if let Err(error) = spent {
            eprintln!("dotori: the invite stays open: {error}");
        }
    }

    fn seen(&self) -> Seen {
        self.with(|connection| {
            let mut select = connection.prepare("SELECT key, state, changed_ms FROM links")?;
            let peers = select
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        SeenPeer {
                            state: LinkState::from_code(&row.get::<_, String>(1)?)
                                .unwrap_or_default(),
                            at: seconds(row.get(2)?),
                            via: None,
                        },
                    ))
                })?
                .collect::<rusqlite::Result<HashMap<String, SeenPeer>>>()?;
            let mut peers = peers;
            let mut vias = connection.prepare("SELECT key, value FROM kept WHERE key LIKE ?1")?;
            for via in vias.query_map([format!("{VIA}%")], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })? {
                let (key, via) = via?;
                if let Some(peer) = key.strip_prefix(VIA).and_then(|peer| peers.get_mut(peer)) {
                    peer.via = Some(via);
                }
            }
            Ok(Seen { peers })
        })
        .unwrap_or_default()
    }

    fn keep_seen(&self, seen: &Seen) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute("DELETE FROM links", [])?;
                connection.execute("DELETE FROM kept WHERE key LIKE ?1", [format!("{VIA}%")])?;
                let mut insert = connection
                    .prepare("INSERT INTO links (key, state, changed_ms) VALUES (?1, ?2, ?3)")?;
                let mut via =
                    connection.prepare("INSERT INTO kept (key, value) VALUES (?1, ?2)")?;
                for (key, peer) in &seen.peers {
                    insert.execute(params![key, peer.state.code(), ms(peer.at)])?;
                    if let Some(through) = &peer.via {
                        via.execute(params![format!("{VIA}{key}"), through])?;
                    }
                }
                Ok(())
            })
        })
    }
}

impl PcStore {
    fn read_book(connection: &Connection) -> rusqlite::Result<Book> {
        let mut peers = connection.prepare(
            "SELECT key, device, name, address, since_ms, heard_ms FROM peers \
             ORDER BY since_ms, key",
        )?;
        let peers = peers
            .query_map([], |row| {
                Ok(Peer {
                    public_key: row.get(0)?,
                    device: row.get(1)?,
                    name: row.get(2)?,
                    address: row.get(3)?,
                    since: seconds(row.get(4)?),
                    heard: seconds(row.get(5)?),
                    window: false,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut peers = peers;
        let mut windows = connection.prepare("SELECT key FROM kept WHERE key LIKE ?1")?;
        for window in windows.query_map([format!("{WINDOW}%")], |row| row.get::<_, String>(0))? {
            let window = window?;
            if let Some(peer) = window
                .strip_prefix(WINDOW)
                .and_then(|key| peers.iter_mut().find(|peer| peer.public_key == key))
            {
                peer.window = true;
            }
        }
        let mut removed = connection.prepare("SELECT key FROM removed_peers")?;
        let removed = removed
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Book { peers, removed })
    }

    fn write_book(connection: &Connection, book: &Book) -> rusqlite::Result<()> {
        connection.execute_batch("DELETE FROM peers;")?;
        connection.execute("DELETE FROM kept WHERE key LIKE ?1", [format!("{WINDOW}%")])?;
        let mut window = connection.prepare("INSERT INTO kept (key, value) VALUES (?1, '')")?;
        let mut peer = connection.prepare(
            "INSERT INTO peers (key, device, name, address, since_ms, heard_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for kept in &book.peers {
            peer.execute(params![
                kept.public_key,
                kept.device,
                kept.name,
                kept.address,
                ms(kept.since),
                ms(kept.heard)
            ])?;
            if kept.window {
                window.execute([format!("{WINDOW}{}", kept.public_key)])?;
            }
        }
        let mut removed = connection
            .prepare("INSERT INTO removed_peers (key) VALUES (?1) ON CONFLICT (key) DO NOTHING")?;
        for key in &book.removed {
            removed.execute([key])?;
        }
        connection.execute_batch(
            "DELETE FROM push_seats WHERE phone IN (SELECT key FROM removed_peers); \
             DELETE FROM links WHERE key IN (SELECT key FROM removed_peers);",
        )?;
        connection.execute(
            "DELETE FROM kept WHERE key IN (SELECT ?1 || key FROM removed_peers)",
            [VIA],
        )?;
        Ok(())
    }
}
