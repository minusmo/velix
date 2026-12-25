use velix_vim::Clipboard;

/// The operating system clipboard, connected on first use.
#[derive(Default)]
pub struct SystemClipboard {
    // Kept open: on X11 the copied text is served by this connection.
    connection: Option<arboard::Clipboard>,
}

impl SystemClipboard {
    fn connect(&mut self) -> Result<&mut arboard::Clipboard, String> {
        if self.connection.is_none() {
            self.connection = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
        }
        Ok(self.connection.as_mut().expect("connected above"))
    }

    fn reconnect(&mut self) -> Result<&mut arboard::Clipboard, String> {
        self.connection = None;
        self.connect()
    }
}

impl Clipboard for SystemClipboard {
    fn get(&mut self) -> Result<Option<String>, String> {
        match self.connect()?.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(_) => match self.reconnect()?.get_text() {
                Ok(text) => Ok(Some(text)),
                Err(arboard::Error::ContentNotAvailable) => Ok(None),
                Err(e) => Err(e.to_string()),
            },
        }
    }

    fn set(&mut self, text: &str) -> Result<(), String> {
        if self.connect()?.set_text(text).is_ok() {
            return Ok(());
        }
        self.reconnect()?
            .set_text(text)
            .map_err(|e| e.to_string())
    }
}
