use std::{collections::HashMap, sync::Arc};

use tokio::sync::{RwLock, mpsc::UnboundedSender};

#[derive(Debug, Clone, serde::Serialize)]
pub struct SocketSignal {
    pub subject: String,

    #[serde(flatten)]
    pub signal: nim::signals::RawSignal,
}

#[derive(Clone, Default)]
pub struct Sockets {
    inner: Arc<RwLock<SocketState>>,
}

#[derive(Default)]
struct SocketState {
    active: HashMap<String, SocketSignal>,
    subscriptions: HashMap<uuid::Uuid, UnboundedSender<SocketSignal>>,
}

impl Sockets {
    pub async fn open(&self) -> Subscription {
        let id = uuid::Uuid::now_v7();
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        let mut map = self.inner.write().await;
        for signal in map.active.values() {
            let _ = sender.send(signal.clone());
        }

        map.subscriptions.insert(id, sender);
        Subscription { id, receiver }
    }

    pub async fn close(&self, subscription: Subscription) {
        let mut map = self.inner.write().await;
        map.subscriptions.remove(&subscription.id);
    }

    pub async fn send(&self, subject: String, signal: nim::signals::RawSignal) -> nim::error::Result<()> {
        let signal = SocketSignal { subject, signal };
        let mut map = self.inner.write().await;
        let mut dead = Vec::new();

        if let Ok(content) = serde_json::from_str::<serde_json::Value>(signal.signal.content.get()) {
            let content = content.get("content").and_then(|value| value.get("json")).unwrap_or(&content);

            match signal.subject.as_str() {
                "nim.message.response.started" => {
                    if let Some(id) = content.get("request_id").and_then(|value| value.as_str()) {
                        map.active.insert(id.to_string(), signal.clone());
                    }
                }
                "nim.message.response.completed" => {
                    if let Some(id) = content.get("reply_to_id").and_then(|value| value.as_str()) {
                        if matches_task(map.active.get(id), content.get("task_id").and_then(|value| value.as_str())) {
                            map.active.remove(id);
                        }
                    }
                }
                "nim.message.response.failed" | "nim.message.response.cancelled" => {
                    if let Some(id) = content
                        .get("request")
                        .unwrap_or(content)
                        .get("id")
                        .and_then(|value| value.as_str())
                    {
                        if matches_task(map.active.get(id), content.get("task_id").and_then(|value| value.as_str())) {
                            map.active.remove(id);
                        }
                    }
                }
                _ => {}
            }
        }

        for (id, sender) in &map.subscriptions {
            if sender.is_closed() {
                dead.push(*id);
                continue;
            };

            sender.send(signal.clone())?;
        }

        for id in &dead {
            map.subscriptions.remove(id);
        }

        Ok(())
    }
}

fn matches_task(active: Option<&SocketSignal>, task_id: Option<&str>) -> bool {
    let Some(task_id) = task_id else {
        return true;
    };

    let Some(active) = active else {
        return true;
    };

    serde_json::from_str::<serde_json::Value>(active.signal.content.get())
        .ok()
        .and_then(|value| {
            value
                .get("content")?
                .get("json")?
                .get("task_id")?
                .as_str()
                .map(str::to_string)
        })
        .is_none_or(|value| value == task_id)
}

pub struct Subscription {
    id: uuid::Uuid,
    receiver: tokio::sync::mpsc::UnboundedReceiver<SocketSignal>,
}

impl std::ops::Deref for Subscription {
    type Target = tokio::sync::mpsc::UnboundedReceiver<SocketSignal>;

    fn deref(&self) -> &Self::Target {
        &self.receiver
    }
}

impl std::ops::DerefMut for Subscription {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.receiver
    }
}
