//! ControlSender command API over the session command channel.

use super::*;

impl ControlSender {
    pub async fn send_text(&self, text: impl Into<String>) -> Result<Uuid, SessionError> {
        self.send_text_with_id(Uuid::now_v7(), text).await
    }

    pub async fn close(&self) -> Result<(), SessionError> {
        self.commands
            .send(Command::Close)
            .await
            .map_err(|_| SessionError::Closed)
    }

    /// Send one transfer control frame and return its message id.
    pub async fn send_transfer(&self, message: TransferMessage) -> Result<Uuid, SessionError> {
        let (reply, receiver) = oneshot::channel();
        self.commands
            .send(Command::SendTransfer { message, reply })
            .await
            .map_err(|_| SessionError::Closed)?;
        // Like every other write command, a wedged actor must not hang an
        // Offer/Complete caller forever.
        timeout(Duration::from_secs(5), receiver)
            .await
            .map_err(|_| SessionError::Timeout)?
            .map_err(|_| SessionError::Closed)?
    }

    pub async fn send_text_with_id(
        &self,
        message_id: Uuid,
        text: impl Into<String>,
    ) -> Result<Uuid, SessionError> {
        let (reply, result) = oneshot::channel();
        self.commands
            .send(Command::SendText {
                message_id,
                text: text.into(),
                reply,
            })
            .await
            .map_err(|_| SessionError::Closed)?;
        timeout(Duration::from_secs(5), result)
            .await
            .map_err(|_| SessionError::Timeout)?
            .map_err(|_| SessionError::Closed)?
    }

    pub async fn send_clipboard_offer(
        &self,
        offer: ClipboardShareOffer,
    ) -> Result<Uuid, SessionError> {
        let (reply, result) = oneshot::channel();
        self.commands
            .send(Command::SendClipboardOffer { offer, reply })
            .await
            .map_err(|_| SessionError::Closed)?;
        timeout(Duration::from_secs(5), result)
            .await
            .map_err(|_| SessionError::Timeout)?
            .map_err(|_| SessionError::Closed)?
    }

    pub async fn send_clipboard_text(
        &self,
        offer_id: Uuid,
        text: impl Into<String>,
        digest: [u8; 32],
    ) -> Result<Uuid, SessionError> {
        let (reply, result) = oneshot::channel();
        self.commands
            .send(Command::SendClipboardText {
                offer_id,
                text: text.into(),
                digest,
                reply,
            })
            .await
            .map_err(|_| SessionError::Closed)?;
        timeout(Duration::from_secs(5), result)
            .await
            .map_err(|_| SessionError::Timeout)?
            .map_err(|_| SessionError::Closed)?
    }

    pub async fn send_clipboard_ack(
        &self,
        offer_id: Uuid,
        accepted: bool,
        applied: bool,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Result<Uuid, SessionError> {
        let (reply, result) = oneshot::channel();
        self.commands
            .send(Command::SendClipboardAck {
                offer_id,
                accepted,
                applied,
                code: code.into(),
                message: message.into(),
                reply,
            })
            .await
            .map_err(|_| SessionError::Closed)?;
        timeout(Duration::from_secs(5), result)
            .await
            .map_err(|_| SessionError::Timeout)?
            .map_err(|_| SessionError::Closed)?
    }
}
