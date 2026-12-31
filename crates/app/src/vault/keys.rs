use std::fs::File;

use dotori_connectors::versioned::bump;
use dotori_connectors::versioned::immediate;
use dotori_secret::Secret;
use rusqlite::OptionalExtension;
use rusqlite::params;

use crate::keychain;
use crate::keychain::Found;
use crate::keychain::KEPT_IN_FILE;
use crate::keychain::KEPT_IN_KEYCHAIN;
use crate::keychain::Key;

use super::CHECK;
use super::KEY_PLACE;
use super::Make;
use super::UNDER_PC;
use super::VAULT_ID;
use super::Vault;

const CHECK_TEXT: &str = "dotori vault";

fn account(id: i64) -> String {
    format!("vault {id}")
}

pub(super) fn seal(key: &Key, name: &str, value: &str) -> Result<Vec<u8>, String> {
    keychain::seal(key, name, value.as_bytes())
}

pub(super) fn open(key: &Key, name: &str, sealed: &[u8]) -> Result<String, String> {
    let opened = keychain::open(key, name, sealed)?;
    String::from_utf8(opened).map_err(|_| format!("the value kept under {name} is not text"))
}

impl Vault {
    pub(super) fn key(&self, make: Make) -> Result<Key, String> {
        let mut held = self.key.lock().expect("unpoisoned");
        if let Some(kept) = *held {
            let key = *kept.expose();
            if self.confirmed(&key)? {
                return Ok(key);
            }
            *held = None;
        }
        let key = match self.find_key()? {
            Found::Key(key) if self.confirmed(&key)? => key,
            Found::Unreadable(error) if self.check()?.is_some() => return Err(error),
            _ => {
                let lock = self.lock()?;
                let found = self.key_locked(make);
                drop(lock);
                found?
            }
        };
        *held = Some(Secret::new(key));
        Ok(key)
    }

    fn key_locked(&self, make: Make) -> Result<Key, String> {
        let check = self.check()?;
        match (self.find_key()?, &check, make) {
            (Found::Key(key), Some(_), _) if self.confirmed(&key)? => Ok(key),
            (Found::Key(_), Some(_), _) => Err(String::from(
                "the vault key here does not open this vault; it was made with another key",
            )),
            (Found::Key(key), None, _) => {
                self.mark(&key)?;
                Ok(key)
            }
            (Found::Unreadable(error), Some(_), _) => Err(error),
            (Found::Gone | Found::Unreadable(_), _, Make::Never)
            | (Found::Gone, Some(_), Make::New) => Err(String::from(
                "the key that opens the vault is gone; give the keys again in the settings window",
            )),
            (Found::Gone, Some(_), Make::Recover) => {
                self.forget_unreadable()?;
                self.make_key()
            }
            (Found::Gone, None, Make::New | Make::Recover) => self.make_key(),
            (Found::Unreadable(_), None, Make::New | Make::Recover) => {
                self.drop_key_file()?;
                self.make_key()
            }
        }
    }

    fn find_key(&self) -> Result<Found, String> {
        match keychain::read_key_file(&self.key_file) {
            Found::Gone => {}
            found => return Ok(found),
        }
        let (Some(id), Some(KEPT_IN_KEYCHAIN)) = (self.meta(VAULT_ID)?, self.meta(KEY_PLACE)?)
        else {
            return Ok(Found::Gone);
        };
        if !self.keychain {
            return Ok(Found::Gone);
        }
        if let Some(sealed) = self.kept_check(UNDER_PC)? {
            match self.pc.keychain_key() {
                Ok(Some(pc)) => {
                    if let Some(key) = keychain::open(&pc, UNDER_PC, &sealed)
                        .ok()
                        .and_then(|key| Key::try_from(key).ok())
                        && self.confirmed(&key)?
                    {
                        return Ok(Found::Key(key));
                    }
                }
                Ok(None) => {}
                Err(error) => return Ok(Found::Unreadable(error)),
            }
        }
        let found = keychain::read_keychain(&account(id));
        if let Found::Key(key) = &found
            && self.confirmed(key)?
        {
            self.keep_under_pc(key);
        }
        Ok(found)
    }

    fn keep_under_pc(&self, key: &Key) {
        let kept = self.pc.keychain_key().and_then(|pc| {
            let Some(pc) = pc else {
                return Ok(());
            };
            let sealed = keychain::seal(&pc, UNDER_PC, key)?;
            self.with(|connection| {
                connection.execute(
                    "INSERT OR REPLACE INTO checks (name, sealed) VALUES (?1, ?2)",
                    params![UNDER_PC, sealed],
                )?;
                Ok(())
            })
        });
        if let Err(error) = kept {
            eprintln!("dotori: the vault still needs a keychain item of its own: {error}");
        }
    }

    fn meta(&self, key: &str) -> Result<Option<i64>, String> {
        self.with(|connection| {
            connection
                .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
                    row.get(0)
                })
                .optional()
        })
    }

    fn check(&self) -> Result<Option<Vec<u8>>, String> {
        self.kept_check(CHECK)
    }

    fn kept_check(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        self.with(|connection| {
            connection
                .query_row("SELECT sealed FROM checks WHERE name = ?1", [name], |row| {
                    row.get(0)
                })
                .optional()
        })
    }

    fn confirmed(&self, key: &Key) -> Result<bool, String> {
        Ok(self
            .check()?
            .is_some_and(|sealed| open(key, CHECK, &sealed).is_ok_and(|text| text == CHECK_TEXT)))
    }

    fn make_key(&self) -> Result<Key, String> {
        let key = keychain::new_key()?;
        let id = keychain::new_id()?;
        let place = if self.keychain && keychain::write_keychain(&account(id), &key) {
            KEPT_IN_KEYCHAIN
        } else {
            keychain::write_key_file(&self.key_file, &key)?;
            KEPT_IN_FILE
        };
        self.with(|connection| {
            immediate(connection, |connection| {
                for (key, value) in [(VAULT_ID, id), (KEY_PLACE, place)] {
                    connection.execute(
                        "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
                        params![key, value],
                    )?;
                }
                Ok(())
            })
        })?;
        self.mark(&key)?;
        if place == KEPT_IN_KEYCHAIN {
            self.keep_under_pc(&key);
        }
        Ok(key)
    }

    fn mark(&self, key: &Key) -> Result<(), String> {
        let sealed = seal(key, CHECK, CHECK_TEXT)?;
        self.with(|connection| {
            connection.execute(
                "INSERT OR IGNORE INTO checks (name, sealed) VALUES (?1, ?2)",
                params![CHECK, sealed],
            )?;
            Ok(())
        })
    }

    fn drop_key_file(&self) -> Result<(), String> {
        match std::fs::remove_file(&self.key_file) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("{}: {error}", self.key_file.display())),
        }
    }

    fn forget_unreadable(&self) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute(
                    "UPDATE secrets SET sealed = NULL, changed_ms = 0 WHERE sealed IS NOT NULL",
                    [],
                )?;
                connection.execute("DELETE FROM checks", [])?;
                bump(connection)
            })
        })
    }

    fn lock(&self) -> Result<File, String> {
        keychain::lock(&self.lock_file)
    }
}
