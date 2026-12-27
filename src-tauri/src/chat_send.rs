//! ChatRuntime outgoing message and retry flows.

use super::*;

impl ChatRuntime {
    pub async fn send(
        self: &Arc<Self>,
        peer: ChatPeer,
        text: String,
    ) -> Result<ChatMessageView, IpcError> {
        self.check_trusted(peer.device_id)?;
        let text = text.trim().to_string();
        if text.is_empty() {
            return Err(chat_error(
                "empty_message",
                4203,
                "message text cannot be empty",
                false,
            ));
        }
        if text.len() > MAX_TEXT_BYTES {
            return Err(chat_error(
                "message_too_large",
                4203,
                "message exceeds the 32 KiB text limit",
                false,
            ));
        }
        let message_id = Uuid::now_v7();
        let message = ChatMessageView {
            message_id: message_id.to_string(),
            device_id: peer.device_id.to_string(),
            direction: ChatDirection::Sent,
            text: text.clone(),
            state: ChatMessageState::Sending,
            created_at_ms: now_ms(),
            sequence: 0,
            copy_hint: false,
            error_code: None,
            error_message: None,
            retryable: false,
        };
        self.push_message(message.clone());
        let sender = match self.ensure_session(peer.clone()) {
            Ok(sender) => sender,
            Err(error) => {
                self.mark_failed(message_id, &error.code, &error.message, error.retryable);
                return Err(error);
            }
        };
        if sender
            .send(ChatCommand::Send { message_id, text })
            .await
            .is_err()
        {
            self.mark_failed(
                message_id,
                "session_closed",
                "the chat session closed before the message was queued",
                true,
            );
        }
        Ok(self.message(message_id).unwrap_or(message))
    }

    pub async fn retry(
        self: &Arc<Self>,
        peer: ChatPeer,
        message_id: Uuid,
    ) -> Result<ChatMessageView, IpcError> {
        self.check_trusted(peer.device_id)?;
        let message = self.message(message_id).ok_or_else(|| {
            chat_error(
                "message_not_found",
                4204,
                "chat message is no longer in memory",
                false,
            )
        })?;
        if message.device_id != peer.device_id.to_string()
            || !matches!(message.state, ChatMessageState::Failed)
        {
            return Err(chat_error(
                "message_not_retryable",
                4205,
                "only a failed message can be retried",
                false,
            ));
        }
        self.update_state(message_id, ChatMessageState::Sending, None, None, false);
        self.hub.bump_snapshot();
        let sender = match self.ensure_session(peer.clone()) {
            Ok(sender) => sender,
            Err(error) => {
                self.mark_failed(message_id, &error.code, &error.message, error.retryable);
                return Err(error);
            }
        };
        let retry_text = message.text.clone();
        if sender
            .send(ChatCommand::Send {
                message_id,
                text: retry_text,
            })
            .await
            .is_err()
        {
            self.mark_failed(
                message_id,
                "session_closed",
                "the chat session closed before the retry was queued",
                true,
            );
        }
        self.message(message_id).ok_or_else(|| {
            chat_error(
                "message_not_found",
                4204,
                "chat message is no longer in memory",
                false,
            )
        })
    }
}
