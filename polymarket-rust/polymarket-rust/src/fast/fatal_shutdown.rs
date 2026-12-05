//! DEC-0007 / R7-REV-003（T-02）：durable Halt 写库失败时的进程级致命信号。
//!
//! 设计约束：
//! - **底层库不得调用 `std::process::exit()`**；本模块只负责产生信号与 sidecar 痕迹；
//! - 真正的关闭顺序（停消费、关交易入口、受控退出）由服务生命周期管理层
//!   （`src/bin/server.rs`）执行；
//! - sidecar 只是第三重辅助证据，不替代 `settlement_gate_state` 持久化 Halt。

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use tokio::sync::Notify;

/// 致命关闭事件（写入 `halt_sidecar.json`）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FatalEvent {
    pub trade_id: String,
    pub reason: String,
    pub timestamp: String,
}

/// 进程级致命关闭信号（可跨任务共享）。
#[derive(Debug, Default)]
pub struct FatalShutdown {
    pending: AtomicBool,
    event: Mutex<Option<FatalEvent>>,
    notify: Notify,
}

impl FatalShutdown {
    pub fn new() -> Self {
        Self::default()
    }

    /// 触发致命关闭。首个事件为准（后续触发不覆盖原因，避免丢失根因）。
    pub fn trigger(&self, trade_id: &str, reason: &str) -> FatalEvent {
        let event = FatalEvent {
            trade_id: trade_id.to_string(),
            reason: reason.to_string(),
            timestamp: chrono::Utc::now().to_rfc3339(),
        };
        {
            let mut slot = self.event.lock().unwrap();
            if slot.is_none() {
                *slot = Some(event.clone());
            }
        }
        self.pending.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
        event
    }

    pub fn is_pending(&self) -> bool {
        self.pending.load(Ordering::SeqCst)
    }

    pub fn snapshot(&self) -> Option<FatalEvent> {
        self.event.lock().unwrap().clone()
    }

    /// 等待致命事件（供服务生命周期管理层）。
    pub async fn wait(&self) -> FatalEvent {
        loop {
            // 先注册 notified 再检查，避免 notify_waiters 与首次检查之间的丢失唤醒。
            let notified = self.notify.notified();
            if let Some(event) = self.snapshot() {
                return event;
            }
            notified.await;
        }
    }
}

/// best-effort 写 sidecar：临时文件 + fsync + 原子替换。
///
/// 失败由调用方记录日志，不得阻止关闭流程；不得包含任何敏感信息。
pub fn write_sidecar(path: &Path, event: &FatalEvent) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(event)
        .map_err(|e| std::io::Error::other(format!("序列化 sidecar 失败: {e}")))?;
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(&data)?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_is_atomic_and_contains_required_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("halt_sidecar.json");
        let event = FatalEvent {
            trade_id: "tr-sidecar-1".into(),
            reason: "durable_halt_failed".into(),
            timestamp: "2026-11-26T00:00:00Z".into(),
        };

        write_sidecar(&path, &event).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let parsed: FatalEvent = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed, event);
        assert!(
            !path.with_extension("json.tmp").exists(),
            "临时文件必须已被替换"
        );

        // 覆盖写（再次触发）也必须成功且内容完整
        let event2 = FatalEvent {
            trade_id: "tr-sidecar-2".into(),
            reason: "durable_halt_failed".into(),
            timestamp: "2026-11-26T00:00:01Z".into(),
        };
        write_sidecar(&path, &event2).unwrap();
        let parsed2: FatalEvent =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(parsed2, event2);
    }

    #[tokio::test]
    async fn trigger_is_sticky_and_first_reason_wins() {
        let signal = FatalShutdown::new();
        assert!(!signal.is_pending());
        assert!(signal.snapshot().is_none());

        signal.trigger("tr-a", "first");
        signal.trigger("tr-b", "second");
        assert!(signal.is_pending());
        let event = signal.wait().await;
        assert_eq!(event.trade_id, "tr-a");
        assert_eq!(event.reason, "first");
    }
}
