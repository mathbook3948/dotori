//! Where each phone wants its notifications pushed while it sleeps.

use dotori_link::notice::Pusher;
use dotori_link::notice::Seat;
use dotori_secret::Secret;
use rusqlite::params;

use super::PcStore;

const APPLE: &str = "apple";
const GOOGLE: &str = "google";

impl PcStore {
    /// Keeps `push` as where the phone `phone` wants its notifications pushed, or forgets it with
    /// `None`. A phone the owner took away keeps nothing.
    pub(crate) fn keep_seat(&self, phone: &str, push: Option<&Seat>) -> Result<(), String> {
        self.with(|connection| {
            match push {
                Some(seat) => connection.execute(
                    "INSERT INTO push_seats (phone, address, seal, pusher) \
                     SELECT ?1, ?2, ?3, ?4 \
                     WHERE NOT EXISTS (SELECT 1 FROM removed_peers WHERE key = ?1) \
                     ON CONFLICT (phone) DO UPDATE SET \
                     address = excluded.address, seal = excluded.seal, pusher = excluded.pusher",
                    params![
                        phone,
                        seat.address.expose(),
                        seat.seal.expose(),
                        match seat.pusher {
                            Pusher::Apple => APPLE,
                            Pusher::Google => GOOGLE,
                        }
                    ],
                )?,
                None => connection.execute("DELETE FROM push_seats WHERE phone = ?1", [phone])?,
            };
            Ok(())
        })
    }

    /// Every phone's push seat, by the phone's public key in hex.
    pub(crate) fn seats(&self) -> Result<Vec<(String, Seat)>, String> {
        self.with(|connection| {
            let mut select =
                connection.prepare("SELECT phone, address, seal, pusher FROM push_seats")?;
            let rows = select.query_map([], |row| {
                let pusher: String = row.get(3)?;
                Ok((
                    row.get::<_, String>(0)?,
                    Seat {
                        address: Secret::new(row.get(1)?),
                        seal: Secret::new(row.get(2)?),
                        pusher: if pusher == APPLE {
                            Pusher::Apple
                        } else {
                            Pusher::Google
                        },
                    },
                ))
            })?;
            rows.collect()
        })
    }
}
