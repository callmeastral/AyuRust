//! Stream DC, bootstrap clock and requests. Only the file method has the
//! special "not published yet" retry contract. Never retry unrelated RPCs
//! at the video polling rate.
use super::*;

const MAX: i32 = 1024 * 1024;
pub(super) type SinkResult<T> = std::result::Result<T, Fault>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    Resync,
    Rejoin,
    Codec,
    Output,
    Stopped,
}
fn unavailable(e: &InvocationError) -> Fault {
    match e {
        InvocationError::Rpc(v)
            if matches!(
                v.name.as_str(),
                "GROUPCALL_JOIN_MISSING" | "GROUPCALL_FORBIDDEN"
            ) =>
        {
            Fault::Rejoin
        }
        _ => Fault::Resync,
    }
}
fn early(e: &InvocationError) -> bool {
    matches!(e,InvocationError::Rpc(v) if matches!(v.name.as_str(),"TIME_TOO_BIG"|"FLOOD_WAIT"|"FLOOD_PREMIUM_WAIT"))
}
fn buffered(end: i64) -> Option<i64> {
    (end >= 3000).then(|| (end / 1000 - 2) * 1000)
}
fn channel_time(channels: Vec<te::GroupCallStreamChannel>) -> Option<i64> {
    channels
        .into_iter()
        .filter_map(|te::GroupCallStreamChannel::Channel(c)| {
            (c.channel > 0).then_some((c.channel, c.last_timestamp_ms))
        })
        .filter_map(|(n, ms)| Some((n, buffered(ms)?)))
        .min_by_key(|(n, _)| *n != 1)
        .map(|(_, stamp)| stamp)
}

pub(super) trait ServerApi: Clone + Send + Sync + 'static {
    fn clock(&self) -> impl Future<Output = Result<i32, InvocationError>> + Send;
    fn channels(
        &self,
        dc: i32,
        req: tf::phone::GetGroupCallStreamChannels,
    ) -> impl Future<Output = Result<Vec<te::GroupCallStreamChannel>, InvocationError>> + Send;
    fn chunk(
        &self,
        dc: i32,
        req: &tf::upload::GetFile,
    ) -> impl Future<Output = Result<te::upload::File, InvocationError>> + Send;
}
impl ServerApi for Client {
    async fn clock(&self) -> Result<i32, InvocationError> {
        let te::updates::State::State(v) = self.invoke(&tf::updates::GetState {}).await?;
        Ok(v.date)
    }
    async fn channels(
        &self,
        dc: i32,
        req: tf::phone::GetGroupCallStreamChannels,
    ) -> Result<Vec<te::GroupCallStreamChannel>, InvocationError> {
        let te::phone::GroupCallStreamChannels::Channels(v) = self.invoke_in_dc(dc, &req).await?;
        Ok(v.channels)
    }
    async fn chunk(
        &self,
        dc: i32,
        req: &tf::upload::GetFile,
    ) -> Result<te::upload::File, InvocationError> {
        self.invoke_in_dc(dc, req).await
    }
}

#[derive(Clone)]
pub(super) struct Media<C = Client> {
    pub dc: i32,
    pub call: te::InputGroupCall,
    pub client: C,
    pub kind: Mode,
}
impl<C: ServerApi> Media<C> {
    pub(super) async fn first(&self, answer: Option<i32>) -> SinkResult<i64> {
        let wait = Duration::from_secs(8);
        if self.kind == Mode::Mixed {
            let seconds = match answer {
                Some(s) => s,
                None => timeout(wait, self.client.clock())
                    .await
                    .map_err(|_| Fault::Resync)?
                    .map_err(|e| unavailable(&e))?,
            };
            return buffered(i64::from(seconds) * 1000).ok_or(Fault::Resync);
        }
        loop {
            let request = tf::phone::GetGroupCallStreamChannels {
                call: self.call.clone(),
            };
            let names = timeout(wait, self.client.channels(self.dc, request))
                .await
                .map_err(|_| Fault::Resync)?
                .map_err(|e| unavailable(&e))?;
            if let Some(at) = channel_time(names) {
                return Ok(at);
            }
            sleep(Duration::from_secs(1)).await;
        }
    }
    pub(super) async fn get(&self, at: i64, video: Option<(i32, i32)>) -> SinkResult<Vec<u8>> {
        let (video_channel, video_quality) = video.unzip();
        let request = tf::upload::GetFile {
            precise: false,
            cdn_supported: false,
            location: tt::InputGroupCallStream {
                call: self.call.clone(),
                time_ms: at,
                scale: 0,
                video_channel,
                video_quality,
            }
            .into(),
            offset: 0,
            limit: MAX,
        };
        loop {
            match self.client.chunk(self.dc, &request).await {
                Ok(te::upload::File::File(f)) if (1..=MAX as usize).contains(&f.bytes.len()) => {
                    return Ok(f.bytes);
                }
                Ok(_) => return Err(Fault::Resync),
                Err(e) if early(&e) => sleep(Duration::from_millis(100)).await,
                Err(e) => return Err(unavailable(&e)),
            }
        }
    }
}
