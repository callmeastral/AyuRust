use super::*;
#[test]
fn broadcast_join_requires_explicit_valid_flags() {
    for (raw, want) in [
        (r#"{"transport":{}}"#, None),
        (r#"{"stream":true}"#, Some(Mode::Mixed)),
        (r#"{"stream":true,"rtmp":false}"#, Some(Mode::Mixed)),
        (r#"{"stream":true,"rtmp":true}"#, Some(Mode::Unified)),
    ] {
        assert_eq!(mode(raw).unwrap(), want);
    }
    for raw in [
        r#"{"stream":"true"}"#,
        r#"{"rtmp":true}"#,
        r#"{"stream":false,"rtmp":true}"#,
        "[]",
        "",
    ] {
        assert!(mode(raw).is_err())
    }
}

use grammers_client::tl::Serializable;
use std::collections::VecDeque;

#[derive(Clone, Default)]
struct Replay(Arc<Mutex<VecDeque<Step>>>);
enum Step {
    Clock,
    Channels(Vec<(i32, i64)>),
    File(i64, Option<(i32, i32)>, Reply),
}
enum Reply {
    Rpc(i32, &'static str),
    Redirect,
    File(Vec<u8>),
}

fn call() -> te::InputGroupCall {
    tt::InputGroupCall {
        id: 87,
        access_hash: 91,
    }
    .into()
}
impl files::ServerApi for Replay {
    async fn clock(&self) -> Result<i32, InvocationError> {
        assert!(matches!(self.next(), Step::Clock));
        Ok(134)
    }
    async fn channels(
        &self,
        dc: i32,
        request: tf::phone::GetGroupCallStreamChannels,
    ) -> Result<Vec<te::GroupCallStreamChannel>, InvocationError> {
        assert_eq!(request.call.to_bytes(), call().to_bytes());
        assert_eq!(dc, 4);
        let Step::Channels(channels) = self.next() else {
            panic!("wrong bootstrap")
        };
        Ok(channels
            .into_iter()
            .map(|(channel, last_timestamp_ms)| {
                tt::GroupCallStreamChannel {
                    channel,
                    last_timestamp_ms,
                    scale: 3,
                }
                .into()
            })
            .collect())
    }
    async fn chunk(
        &self,
        dc: i32,
        request: &tf::upload::GetFile,
    ) -> Result<te::upload::File, InvocationError> {
        let Step::File(ms, video, reply) = self.next() else {
            panic!("wrong channel")
        };
        assert_eq!(dc, 4);
        let (video_channel, video_quality) = video.unzip();
        let expected = tf::upload::GetFile {
            precise: false,
            cdn_supported: false,
            offset: 0,
            limit: 1 << 20,
            location: tt::InputGroupCallStream {
                call: call(),
                time_ms: ms,
                scale: 0,
                video_channel,
                video_quality,
            }
            .into(),
        };
        assert_eq!(request.to_bytes(), expected.to_bytes());
        match reply {
            Reply::Rpc(error_code, name) => Err(InvocationError::Rpc(
                tt::RpcError {
                    error_code,
                    error_message: name.into(),
                }
                .into(),
            )),
            Reply::Redirect => Ok(tt::upload::FileCdnRedirect {
                dc_id: 2,
                file_token: vec![],
                encryption_key: vec![],
                encryption_iv: vec![],
                file_hashes: vec![],
            }
            .into()),
            Reply::File(bytes) => Ok(tt::upload::File {
                r#type: te::storage::FileType::FileUnknown,
                mtime: 0,
                bytes,
            }
            .into()),
        }
    }
}
impl Replay {
    fn media(kind: Mode, steps: Vec<Step>) -> Media<Self> {
        Media {
            kind,
            dc: 4,
            client: Self(Arc::new(Mutex::new(steps.into()))),
            call: call(),
        }
    }
    fn next(&self) -> Step {
        self.0
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected download")
    }
    fn done(&self) {
        assert!(self.0.lock().unwrap().is_empty())
    }
}
#[tokio::test]
async fn broadcast_unified_waits_for_publisher_then_retries_exact_chunk() {
    use Step::*;
    let camera = Some((1, 2));
    let room = Replay::media(
        Mode::Unified,
        vec![
            Channels(vec![]),
            Channels(vec![(3, 120_000), (1, 183_927)]),
            File(181_000, camera, Reply::Rpc(400, "TIME_TOO_BIG")),
            File(181_000, camera, Reply::Rpc(420, "FLOOD_WAIT_4")),
            File(181_000, camera, Reply::File(vec![91])),
        ],
    );
    let started = Instant::now();
    let at = room.first(Some(994)).await.unwrap();
    assert_eq!(at, 181_000);
    assert_eq!(room.get(at, camera).await.unwrap(), [91]);
    assert!(started.elapsed() >= Duration::from_millis(1170));
    room.client.done();
}

#[tokio::test]
async fn broadcast_mixed_uses_join_date_then_server_clock_and_distinct_errors() {
    use Step::*;
    let room = Replay::media(
        Mode::Mixed,
        vec![
            File(98_000, None, Reply::File(vec![1])),
            File(99_000, Some((3, 0)), Reply::Redirect),
            Clock,
            File(132_000, None, Reply::Rpc(400, "GROUPCALL_JOIN_MISSING")),
            File(132_000, None, Reply::Rpc(403, "GROUPCALL_FORBIDDEN")),
            File(132_000, None, Reply::Rpc(400, "GROUPCALL_INVALID")),
            File(132_000, None, Reply::File(vec![])),
        ],
    );
    let at = room.first(Some(100)).await.unwrap();
    assert_eq!(at, 98_000);
    assert_eq!(room.get(at, None).await.unwrap(), [1]);
    assert_eq!(room.get(at + 1000, Some((3, 0))).await, Err(Fault::Resync));
    let synced = room.first(None).await.unwrap();
    assert_eq!(synced, 132_000);
    for e in [Fault::Rejoin, Fault::Rejoin, Fault::Resync, Fault::Resync] {
        assert_eq!(room.get(synced, None).await, Err(e));
    }
    room.client.done()
}

#[tokio::test]
async fn broadcast_pending_wait_is_cancellable_without_polling_again() {
    let room = Replay::media(Mode::Unified, vec![Step::Channels(vec![(1, -1)])]);
    assert!(
        timeout(Duration::from_millis(15), room.first(None))
            .await
            .is_err()
    );
    room.client.done()
}

#[test]
fn broadcast_leave_event_only_ends_this_call_and_this_identity() {
    let ctl = Control::new();
    ctl.select_stream(Some(Mode::Unified));
    let mut who = Listener {
        id: 200,
        actor: 34,
        source: 15,
        established: false,
        version: 4,
    };
    let event = |id, peer, source, version, left| RoomPulse {
        id,
        chat: None,
        change: RoomChange::Guests {
            version,
            versioned: true,
            changes: vec![(
                RoomMember {
                    peer,
                    source,
                    mine: true,
                    can_unmute: true,
                    ..Default::default()
                },
                left,
                false,
            )],
        },
    };
    for p in [
        event(200, 34, 15, 5, false),
        event(200, 34, 15, 4, true),
        event(200, 34, 1, 6, true),
        event(199, 34, 15, 7, true),
        event(200, 33, 15, 8, true),
    ] {
        who.push(p, &ctl);
        assert!(!ctl.stopped() && !ctl.can_speak())
    }
    who.push(event(200, 34, 15, 9, true), &ctl);
    assert!(ctl.stopped())
}
