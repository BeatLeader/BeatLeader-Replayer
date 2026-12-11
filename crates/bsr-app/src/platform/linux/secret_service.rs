use std::collections::HashMap;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const DEST: &str = "org.freedesktop.secrets";
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
const DEFAULT_COLLECTION: &str = "/org/freedesktop/secrets/aliases/default";
const SERVICE: &str = "org.freedesktop.Secret.Service";
const COLLECTION: &str = "org.freedesktop.Secret.Collection";
const ITEM: &str = "org.freedesktop.Secret.Item";
const PROMPT: &str = "org.freedesktop.Secret.Prompt";
const LABEL: &str = "Beat Saber Replayer login";
const NO_PROMPT: &str = "/";

/// (session, parameters, value, content type)
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

fn error(e: zbus::Error) -> String {
    format!("the Secret Service: {e}")
}

fn attributes() -> HashMap<&'static str, &'static str> {
    HashMap::from([
        ("application", "com.beatleader.replay"),
        ("purpose", "login"),
    ])
}

struct Keyring {
    connection: Connection,
    session: OwnedObjectPath,
}

impl Keyring {
    fn open() -> Result<Keyring, String> {
        let connection = Connection::session().map_err(error)?;
        let service = Proxy::new(&connection, DEST, SERVICE_PATH, SERVICE).map_err(error)?;
        let (_, session): (OwnedValue, OwnedObjectPath) = service
            .call("OpenSession", &("plain", Value::from("")))
            .map_err(error)?;
        Ok(Keyring {
            connection,
            session,
        })
    }

    fn proxy(&self, path: &str, interface: &'static str) -> Result<Proxy<'_>, String> {
        Proxy::new(&self.connection, DEST, path.to_owned(), interface).map_err(error)
    }

    /// The system's unlock dialog; None when dismissed.
    fn prompt(&self, path: &OwnedObjectPath) -> Result<Option<OwnedValue>, String> {
        let prompt = self.proxy(path.as_str(), PROMPT)?;
        let mut completed = prompt.receive_signal("Completed").map_err(error)?;
        prompt.call::<_, _, ()>("Prompt", &("",)).map_err(error)?;
        let message = completed.next().ok_or("the keyring's prompt closed")?;
        let (dismissed, result): (bool, OwnedValue) =
            message.body().deserialize().map_err(error)?;
        Ok((!dismissed).then_some(result))
    }

    /// The login's items, unlocked first when the keyring is locked.
    fn items(&self) -> Result<Vec<OwnedObjectPath>, String> {
        let service = self.proxy(SERVICE_PATH, SERVICE)?;
        let (mut unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = service
            .call("SearchItems", &(attributes(),))
            .map_err(error)?;
        if locked.is_empty() {
            return Ok(unlocked);
        }
        let (now, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
            service.call("Unlock", &(locked,)).map_err(error)?;
        unlocked.extend(now);
        if prompt.as_str() != NO_PROMPT {
            if let Some(result) = self.prompt(&prompt)? {
                unlocked.extend(Vec::<OwnedObjectPath>::try_from(result).unwrap_or_default());
            }
        }
        Ok(unlocked)
    }
}

pub(crate) fn load_login_secret() -> Result<Option<String>, String> {
    let keyring = Keyring::open()?;
    let Some(item) = keyring.items()?.into_iter().next() else {
        return Ok(None);
    };
    let secret: Secret = keyring
        .proxy(item.as_str(), ITEM)?
        .call("GetSecret", &(&keyring.session,))
        .map_err(error)?;
    String::from_utf8(secret.2)
        .map(Some)
        .map_err(|_| "the stored login is no text".to_owned())
}

pub(crate) fn save_login_secret(secret: &str) -> Result<(), String> {
    let keyring = Keyring::open()?;
    let collection = keyring.proxy(DEFAULT_COLLECTION, COLLECTION)?;
    let properties: HashMap<&str, Value> = HashMap::from([
        ("org.freedesktop.Secret.Item.Label", Value::from(LABEL)),
        (
            "org.freedesktop.Secret.Item.Attributes",
            Value::from(attributes()),
        ),
    ]);
    let secret: Secret = (
        keyring.session.clone(),
        Vec::new(),
        secret.as_bytes().to_vec(),
        "text/plain".to_owned(),
    );
    let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = collection
        .call("CreateItem", &(properties, secret, true))
        .map_err(error)?;
    if prompt.as_str() != NO_PROMPT && keyring.prompt(&prompt)?.is_none() {
        return Err("the keyring stayed locked".to_owned());
    }
    Ok(())
}

pub(crate) fn delete_login_secret() -> Result<(), String> {
    let keyring = Keyring::open()?;
    for item in keyring.items()? {
        let prompt: OwnedObjectPath = keyring
            .proxy(item.as_str(), ITEM)?
            .call("Delete", &())
            .map_err(error)?;
        if prompt.as_str() != NO_PROMPT {
            keyring.prompt(&prompt)?;
        }
    }
    Ok(())
}
