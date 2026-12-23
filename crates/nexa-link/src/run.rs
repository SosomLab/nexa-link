//! 명령 실행 — 전송 어댑터와 에이전트 런타임을 잇는다.
//!
//! 표준 출력 = 다른 프로그램이 읽는 고정 줄(`id` · `listen` · `ready` · `forward` · `path`),
//! 표준 오류 = 사람이 읽는 기록. 둘 다 영어.

use std::path::Path;
use std::sync::Arc;

use nlink_agent::tunnel::{
    bind_loopback, forward, serve, Audit, ForwardConfig, ServeConfig, StreamReport, TunnelConfig,
    TunnelEnd,
};
use nlink_core::acl::AccessList;
use nlink_core::id::PeerId;
use nlink_core::policy::{EndReason, Route};
use nlink_core::service::Service;
use nlink_core::transport::{PeerAddr, Transport};
use nlink_iroh::{BindOptions, IrohTransport};

use crate::cli::Common;
use crate::home;

/// 기록을 표준 출력 · 표준 오류로 내보낸다. 기기 ID는 줄여 적는다.
#[derive(Debug)]
struct ConsoleAudit;

impl Audit for ConsoleAudit {
    fn route_ready(&self, peer: PeerId, route: Route) {
        let name = match route {
            Route::Direct => "direct",
            Route::RelayLimited => "relay-limited",
        };
        println!("path {name} {}", peer.short());
    }

    fn stream_closed(&self, r: &StreamReport) {
        let service = r.service.map_or_else(|| "-".to_owned(), |s| s.to_string());
        let reply = r.reply.map_or_else(|| "-".to_owned(), |x| format!("{x:?}"));
        match r.outcome {
            Some(o) => eprintln!(
                "stream peer={} service={service} reply={reply} sent={} received={} end={:?}",
                r.peer.short(),
                o.to_peer,
                o.from_peer,
                o.end
            ),
            None => eprintln!(
                "stream peer={} service={service} reply={reply}",
                r.peer.short()
            ),
        }
    }

    fn path_ended(&self, peer: PeerId, reason: EndReason) {
        eprintln!("path ended peer={} reason={reason:?}", peer.short());
    }
}

fn identity(home_dir: &Path) -> Result<[u8; 32], String> {
    home::load_or_create_identity(home_dir, nlink_iroh::generate_secret)
        .map_err(|e| format!("identity in {}: {e}", home_dir.display()))
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    // 스레드 하나 — 상주 메모리 · 유휴 깨어남을 줄인다(DR-7). 처리량이 모자라면 실측 뒤 바꾼다.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("runtime: {e}"))
}

async fn endpoint(home_dir: &Path, common: &Common) -> Result<IrohTransport, String> {
    let secret = identity(home_dir)?;
    let opts = BindOptions {
        relay_urls: common.relay.clone(),
        bind_addrs: common.bind.clone(),
    };
    IrohTransport::bind(secret, opts)
        .await
        .map_err(|e| e.to_string())
}

fn describe(end: &TunnelEnd) -> String {
    match end {
        TunnelEnd::Path(EndReason::NoDirectPath) => {
            "no direct path to the peer (direct-only: session data never goes through a relay)"
                .to_owned()
        }
        TunnelEnd::Path(reason) => format!("path policy ended the tunnel: {reason:?}"),
        TunnelEnd::Transport(e) => e.to_string(),
        TunnelEnd::Listener(kind) => format!("local listener failed: {kind:?}"),
        TunnelEnd::Unsupported(what) => (*what).to_owned(),
        TunnelEnd::NotLoopback => "local listener is not bound to loopback".to_owned(),
    }
}

/// `id` — 이 기기의 ID를 보여 준다(없으면 신원을 만든다).
pub(crate) fn id(home_dir: &Path) -> Result<(), String> {
    println!("{}", nlink_iroh::peer_id_of(&identity(home_dir)?));
    Ok(())
}

/// `expose` — 허용된 기기에게 이 PC의 서비스를 연다.
pub(crate) fn expose(home_dir: &Path, common: &Common, acl: AccessList) -> Result<(), String> {
    runtime()?.block_on(async {
        let transport = Arc::new(endpoint(home_dir, common).await?);
        println!("id {}", transport.local_id());
        for addr in transport.local_addr().direct {
            println!("listen {addr}");
        }
        if acl.is_empty() {
            eprintln!("warning: nobody is allowed yet (use --allow <peer-id>=<service>)");
        }
        println!("ready");
        let cfg = ServeConfig {
            acl,
            tunnel: TunnelConfig::default(),
            audit: Arc::new(ConsoleAudit),
        };
        let end = serve(Arc::clone(&transport), Arc::new(cfg)).await;
        transport.close().await;
        Err(describe(&end))
    })
}

/// `connect` — 상대 PC의 서비스를 이 PC의 loopback 포트로 가져온다.
pub(crate) fn connect(
    home_dir: &Path,
    common: &Common,
    peer: PeerId,
    service: Service,
    port: Option<u16>,
    addrs: Vec<std::net::SocketAddr>,
) -> Result<(), String> {
    let port = port.or(service.default_local_port()).ok_or_else(|| {
        format!("service '{service}' has no default local port; pass --port <local-port>")
    })?;
    runtime()?.block_on(async {
        let transport = endpoint(home_dir, common).await?;
        let target = PeerAddr {
            id: peer,
            relay: common.relay.first().cloned(),
            direct: addrs,
        };
        let conn = transport
            .connect(&target)
            .await
            .map_err(|e| e.to_string())?;
        let listener = bind_loopback(port)
            .await
            .map_err(|e| format!("local port {port}: {e}"))?;
        let local = listener.local_addr().map_err(|e| e.to_string())?;
        println!("forward {local} {service} {peer}");
        let cfg = ForwardConfig {
            service,
            tunnel: TunnelConfig::default(),
            audit: Arc::new(ConsoleAudit),
        };
        let end = forward(Arc::new(conn), listener, Arc::new(cfg)).await;
        transport.close().await;
        Err(describe(&end))
    })
}
