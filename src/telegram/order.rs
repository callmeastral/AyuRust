//! Reserve a turn synchronously as commands arrive. Task scheduling on the
//! worker pool must not reorder messages bound for the same dialog.
use super::Request;
use crate::model::{ChatId, MsgId, Ticket};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
};
use tokio::sync::oneshot;

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
enum Queue {
    Outgoing(ChatId),
    Typing(ChatId),
    Reaction(ChatId, MsgId),
    Presence,
    Dialog(ChatId),
    Contents(ChatId),
}

fn route(req: &Request) -> Option<Queue> {
    use Request::*;
    Some(match req {
        InlineSend(super::InlineSend { chat, .. })
        | Send { chat, .. }
        | PostPoll { chat, .. }
        | SendRound { chat, .. }
        | SendVoice { chat, .. }
        | SendSticker { chat, .. }
        | SendScheduled(chat, _)
        | Forward { to: chat, .. } => Queue::Outgoing(*chat),
        Typing { chat, .. } => Queue::Typing(*chat),
        Status(_) => Queue::Presence,
        UnreadAlerts { target, .. } | ClearAlerts(target) => Queue::Contents(target.chat),
        ReadContents { chat, .. } => Queue::Contents(*chat),
        ApplyTheme(change) => Queue::Dialog(change.chat),
        Dialog(chat, _) | Pin { chat, .. } => Queue::Dialog(*chat),
        Reaction { chat, id, .. }
        | Vote { chat, id, .. }
        | PollEdit { chat, id, .. }
        | RefreshPoll { chat, id } => Queue::Reaction(*chat, *id),
        _ => return None,
    })
}

type Waiters = HashMap<Queue, VecDeque<(Ticket, Option<oneshot::Sender<()>>)>>;
#[derive(Clone, Default)]
pub(super) struct Order(Arc<Mutex<Waiters>>);
pub(super) struct Turn {
    list: Order,
    key: Queue,
    ticket: Ticket,
    ready: oneshot::Receiver<()>,
}
impl Order {
    pub(super) fn reserve(&self, ticket: Ticket, req: &Request) -> Option<Turn> {
        let key = route(req)?;
        let (wake, ready) = oneshot::channel();
        let mut waiting = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let turns = waiting.entry(key).or_default();
        if turns.is_empty() {
            let _ = wake.send(());
            turns.push_back((ticket, None));
        } else {
            turns.push_back((ticket, Some(wake)));
        }
        Some(Turn {
            list: self.clone(),
            key,
            ticket,
            ready,
        })
    }
}
impl Turn {
    pub(super) async fn wait(&mut self) -> Result<(), String> {
        (&mut self.ready)
            .await
            .map_err(|_| "Очередь отправки закрыта".to_owned())
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        let mut waiting = self.list.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(turns) = waiting.get_mut(&self.key) else {
            return;
        };
        let Some(at) = turns.iter().position(|(id, _)| *id == self.ticket) else {
            return;
        };
        turns.remove(at);
        // A cancelled middle upload leaves the active predecessor in place.
        if at == 0
            && let Some((_, wake)) = turns.front_mut()
            && let Some(tx) = wake.take()
        {
            let _ = tx.send(());
        }
        if turns.is_empty() {
            waiting.remove(&self.key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Draft, ForwardOptions, ReplyTarget};
    use tokio::sync::oneshot::error::TryRecvError;
    fn send(chat: ChatId) -> Request {
        Request::Send {
            chat,
            draft: Draft::default(),
            markdown: false,
            preview: true,
        }
    }
    #[tokio::test]
    async fn dropping_a_waiter_does_not_let_other_sends_overtake_the_front() {
        let order = Order::default();
        let mut first = order.reserve(1, &send(101)).unwrap();
        let middle = order.reserve(2, &send(101)).unwrap();
        let mut last = order
            .reserve(
                3,
                &Request::Forward {
                    chat: 88,
                    ids: vec![123],
                    to: 101,
                    options: ForwardOptions::default(),
                },
            )
            .unwrap();
        let mut other = order.reserve(4, &send(88)).unwrap();
        other.wait().await.unwrap();
        first.wait().await.unwrap();
        assert_eq!(last.ready.try_recv(), Err(TryRecvError::Empty));
        drop(middle);
        assert_eq!(last.ready.try_recv(), Err(TryRecvError::Empty));
        drop(first);
        last.wait().await.unwrap();
        drop(last);
        drop(other);
        assert!(order.0.lock().unwrap().is_empty());
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 3)]
    async fn order_is_preserved_under_reversed_task_scheduling_and_cancellation() {
        let order = Order::default();
        let turns = (1..=96)
            .map(|n| {
                let req = if n % 2 == 0 {
                    send(1)
                } else {
                    Request::SendSticker {
                        web_nonce: None,
                        chat: 1,
                        doc: 5,
                        reply: ReplyTarget::default(),
                        silent: false,
                    }
                };
                (n, order.reserve(n, &req).unwrap())
            })
            .collect::<Vec<_>>();
        let received = Arc::new(Mutex::new(Vec::new()));
        let mut tasks = tokio::task::JoinSet::new();
        for (n, mut t) in turns.into_iter().rev() {
            if n % 6 == 0 {
                continue;
            }
            let list = received.clone();
            tasks.spawn(async move {
                t.wait().await.unwrap();
                tokio::task::yield_now().await;
                list.lock().unwrap().push(n);
            });
        }
        tokio::time::timeout(std::time::Duration::from_secs(3), tasks.join_all())
            .await
            .unwrap();
        assert_eq!(
            *received.lock().unwrap(),
            (1..=96).filter(|n| n % 6 != 0).collect::<Vec<_>>()
        );
        assert!(order.0.lock().unwrap().is_empty());
    }
    #[test]
    fn read_receipts_do_not_wait_for_large_transfers() {
        let order = Order::default();
        let _send = order.reserve(1, &send(4)).unwrap();
        assert!(
            order
                .reserve(
                    2,
                    &Request::Read {
                        chat: 4,
                        through: 71
                    }
                )
                .is_none()
        );
        let mut typing = order
            .reserve(
                3,
                &Request::Typing {
                    chat: 4,
                    top: None,
                    cancel: false,
                },
            )
            .unwrap();
        let mut stop = order
            .reserve(
                4,
                &Request::Typing {
                    chat: 4,
                    top: None,
                    cancel: true,
                },
            )
            .unwrap();
        assert_eq!(typing.ready.try_recv(), Ok(()));
        assert_eq!(stop.ready.try_recv(), Err(TryRecvError::Empty));
        drop(typing);
        assert_eq!(stop.ready.try_recv(), Ok(()));
    }
}
