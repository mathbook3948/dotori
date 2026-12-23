//! Where each phone wants its notifications pushed while it sleeps, and when it last said so.

use dotori_core::clock::now_ms;
use dotori_link::notice::Pusher;
use dotori_link::notice::Seat;
use dotori_secret::Secret;
use rusqlite::OptionalExtension;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;

use dotori_connectors::versioned::immediate;

use super::PcStore;

const APPLE: &str = "apple";
const GOOGLE: &str = "google";

/// What the phone `phone`, by its public key in hex, said about its notifications at `said_ms`:
/// where to push them, or `None` when it wants none pushed. The owner's PCs share these, and the
/// one said last wins on each.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptSeat {
    pub(crate) phone: String,
    pub(crate) said_ms: i64,
    pub(crate) push: Option<Seat>,
}

impl PcStore {
    /// Keeps `push` as where the phone `phone` wants its notifications pushed from now on, and
    /// gives it as the other PCs are told it. A phone the owner took away keeps nothing.
    pub(crate) fn keep_seat(
        &self,
        phone: &str,
        push: Option<&Seat>,
    ) -> Result<Option<KeptSeat>, String> {
        let said_ms = self.with(|connection| {
            connection
                .query_row(
                    "INSERT INTO push_seats (phone, said_ms, address, seal, pusher) \
                     SELECT ?1, ?2, ?3, ?4, ?5 \
                     WHERE NOT EXISTS (SELECT 1 FROM removed_peers WHERE key = ?1) \
                     ON CONFLICT (phone) DO UPDATE SET \
                     said_ms = max(excluded.said_ms, push_seats.said_ms + 1), \
                     address = excluded.address, seal = excluded.seal, pusher = excluded.pusher \
                     RETURNING said_ms",
                    params![
                        phone,
                        now_ms(),
                        push.map(|seat| seat.address.expose()),
                        push.map(|seat| seat.seal.expose()),
                        push.map(|seat| code(seat.pusher)),
                    ],
                    |row| row.get(0),
                )
                .optional()
        })?;
        Ok(said_ms.map(|said_ms| KeptSeat {
            phone: phone.to_owned(),
            said_ms,
            push: push.cloned(),
        }))
    }

    /// Takes in the `seats` another PC keeps: each one its phone said later than the one kept
    /// here. A phone the owner took away keeps nothing.
    pub(crate) fn take_seats(&self, seats: &[KeptSeat]) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                let mut take = connection.prepare(
                    "INSERT INTO push_seats (phone, said_ms, address, seal, pusher) \
                     SELECT ?1, ?2, ?3, ?4, ?5 \
                     WHERE NOT EXISTS (SELECT 1 FROM removed_peers WHERE key = ?1) \
                     ON CONFLICT (phone) DO UPDATE SET said_ms = excluded.said_ms, \
                     address = excluded.address, seal = excluded.seal, pusher = excluded.pusher \
                     WHERE excluded.said_ms > push_seats.said_ms",
                )?;
                for KeptSeat {
                    phone,
                    said_ms,
                    push,
                } in seats
                {
                    take.execute(params![
                        phone,
                        said_ms,
                        push.as_ref().map(|seat| seat.address.expose()),
                        push.as_ref().map(|seat| seat.seal.expose()),
                        push.as_ref().map(|seat| code(seat.pusher)),
                    ])?;
                }
                Ok(())
            })
        })
    }

    /// What every phone last said about its notifications, for the other PCs.
    pub(crate) fn kept_seats(&self) -> Result<Vec<KeptSeat>, String> {
        self.with(|connection| {
            let mut select = connection
                .prepare("SELECT phone, said_ms, address, seal, pusher FROM push_seats")?;
            let rows = select.query_map([], |row| {
                let address: Option<String> = row.get(2)?;
                let seal: Option<String> = row.get(3)?;
                let pusher: Option<String> = row.get(4)?;
                Ok(KeptSeat {
                    phone: row.get(0)?,
                    said_ms: row.get(1)?,
                    push: address.zip(seal).map(|(address, seal)| Seat {
                        address: Secret::new(address),
                        seal: Secret::new(seal),
                        pusher: if pusher.as_deref() == Some(APPLE) {
                            Pusher::Apple
                        } else {
                            Pusher::Google
                        },
                    }),
                })
            })?;
            rows.collect()
        })
    }

    /// Every phone's push seat, by the phone's public key in hex.
    pub(crate) fn seats(&self) -> Result<Vec<(String, Seat)>, String> {
        Ok(self
            .kept_seats()?
            .into_iter()
            .filter_map(|kept| Some((kept.phone, kept.push?)))
            .collect())
    }
}

fn code(pusher: Pusher) -> &'static str {
    match pusher {
        Pusher::Apple => APPLE,
        Pusher::Google => GOOGLE,
    }
}
