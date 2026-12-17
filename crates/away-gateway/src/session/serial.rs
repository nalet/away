//! One independent SOL connection. Its input has no path to the graphical
//! desktop and no clipboard, resize, file transfer or automatic terminal reply.
use super::*;
use console::sol;

pub(super) async fn open<C: AsyncRead + AsyncWrite + Unpin>(
    browser: &mut WebSocketStream<C>,
    server: &Server,
    around: &Around,
    taken: &Taken,
) -> Option<(&'static str, String)> {
    let result = async {
        let password = controller_password(browser, around, taken).await?;
        let (_, account, guid) = taken.console.as_ref().ok_or_else(no_password)?;
        sol::open(&taken.address, taken.port, guid, account, &password).await
    }
    .await;
    let mut line = match result {
        Ok(s) => s,
        Err(failed) => {
            let why = channel_error(&failed);
            let step = step_word(failed.step);
            let _ = server.told(&taken.session, "failed", &[("step", step), ("why", why), ("details", &failed.details)]).await;
            let _ = tell(browser, ToBrowser::Failed { step, why, details: &failed.details }).await;
            let _ = browser.close(None).await;
            return None;
        }
    };
    let why = if matches!(server.told(&taken.session, "opened", &[]).await, Ok(200)) {
        let mut shared = around.registry.join(taken);
        connected(&mut line, browser, &mut shared, server, taken, around.stop.clone()).await
    } else {
        "not-recorded"
    };
    line.leave().await;
    Some((why, String::new()))
}

async fn connected<C: AsyncRead + AsyncWrite + Unpin>(
    line: &mut sol::Serial,
    browser: &mut WebSocketStream<C>,
    shared: &mut sharing::Live,
    server: &Server,
    taken: &Taken,
    mut stop: Stop,
) -> &'static str {
    if tell(browser, ToBrowser::Serial).await.is_err() {
        return "browser-gone";
    }
    let mut pending = Vec::new();
    let mut ping = tokio::time::interval(PINGS_EVERY);
    loop {
        tokio::select! {
            ()=stop.wait()=>return "updating",
            _=ping.tick()=>if browser.send(Message::Ping(Vec::new().into())).await.is_err(){return "browser-gone";},
            got=line.read()=>{
                let Ok(bytes)=got else{return "machine";};
                let text=decode(&mut pending,&bytes);
                if !text.is_empty(){
                    shared.output(&text);
                    if tell(browser,ToBrowser::Output(&text)).await.is_err(){return "browser-gone";}
                }
            }
            got=said(browser)=>match got{
                Some(FromBrowser::Input(text)) if shared.input()=>{
                    shared.local(Some((server,&taken.session)));
                    if line.write(text.as_bytes()).await.is_err(){return "machine";}
                }
                Some(FromBrowser::Leaves)=>return "left",
                None=>return "browser-gone",
                _=>{}
            },
            Some(call)=shared.next()=>{
                if let Some((data,reply))=shared.serial(call){
                    if line.write(&data).await.is_err(){
                        let _=reply.send(Err("delivery-unknown"));
                        return "machine";
                    }
                    let _=reply.send(Ok(sharing::accepted()));
                }
            }
        }
    }
}

// Buffer only an incomplete UTF-8 suffix, never a whole line. Console prompts
// are commonly sent without a newline.
fn decode(pending: &mut Vec<u8>, bytes: &[u8]) -> String {
    pending.extend_from_slice(bytes);
    let mut text = String::new();
    let mut from = 0;
    while from < pending.len() {
        match std::str::from_utf8(&pending[from..]) {
            Ok(t) => {
                text.push_str(t);
                from = pending.len();
            }
            Err(error) => {
                let to = from + error.valid_up_to();
                text.push_str(std::str::from_utf8(&pending[from..to]).unwrap_or_default());
                from = to;
                let Some(skip) = error.error_len() else { break };
                text.push(char::REPLACEMENT_CHARACTER);
                from += skip;
            }
        }
    }
    pending.drain(..from);
    text
}
#[test]
fn a_prompt_may_break_in_the_middle_of_a_character() {
    let mut pending = vec![];
    assert_eq!(decode(&mut pending, &[65, 0xe2]), "A");
    assert_eq!(decode(&mut pending, &[0x82, 0xac, 255, 62]), "€�>");
    assert!(pending.is_empty());
}
