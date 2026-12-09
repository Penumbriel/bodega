//! Fila de jobs: instalação, remoção e atualização rodam em FIFO,
//! um por vez, numa task em background. Quem enfileira recebe o
//! `job_id` na hora; o progresso e o fim chegam pelos sinais D-Bus
//! `job_progress` / `job_finished` (ver `store::Store`).

use std::sync::Arc;

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use zbus::object_server::SignalContext;
use zbus::Connection;

use crate::state::Shared;
use crate::store::Store;
use crate::types::JobCommand;

const OBJECT_PATH: &str = "/org/bodega/Store";

/// Um pedido na fila.
pub struct JobRequest {
    pub id: u64,
    pub command: JobCommand,
}

/// Consome a fila até o canal fechar (o daemon nunca fecha sozinho).
pub async fn run_worker(
    shared: Arc<Shared>,
    conn: Connection,
    mut rx: UnboundedReceiver<JobRequest>,
) {
    while let Some(req) = rx.recv().await {
        run_one(&shared, &conn, req).await;
    }
}

async fn run_one(shared: &Arc<Shared>, conn: &Connection, req: JobRequest) {
    // Cancelamento: um job do AUR enfileirado não roda se o AUR foi
    // desligado antes de ele começar. Nada é desinstalado por isso.
    if req.command.is_aur() && !shared.aur_enabled() {
        emit_finished(conn, req.id, false, "cancelado: o AUR foi desativado").await;
        return;
    }

    emit_progress(conn, req.id, &req.command.describe(), 0).await;

    // O progresso sai do backend por um callback síncrono (um `send`
    // no canal); uma task separada repassa cada evento como sinal
    // D-Bus, enquanto o job roda em outra task.
    let (progress_tx, mut progress_rx) = unbounded_channel::<(String, u32)>();
    let backend = shared.backend.clone();
    let command = req.command.clone();
    let conn_for_signals = conn.clone();
    let job_id = req.id;

    let job_task = tokio::spawn(async move {
        let mut cb = |msg: &str, pct: u32| {
            let _ = progress_tx.send((msg.to_string(), pct));
        };
        backend.run_job(&command, &mut cb).await
    });
    let forward_task = tokio::spawn(async move {
        while let Some((msg, pct)) = progress_rx.recv().await {
            emit_progress(&conn_for_signals, job_id, &msg, pct).await;
        }
    });

    let result = job_task.await;
    // O canal fecha quando o job termina (o `progress_tx` morre junto
    // com o callback); aí o repasse termina sozinho.
    let _ = forward_task.await;

    match result {
        Ok(Ok(())) => {
            emit_progress(conn, req.id, "Concluído", 100).await;
            emit_finished(conn, req.id, true, "ok").await;
        }
        Ok(Err(message)) => {
            emit_finished(conn, req.id, false, &message).await;
        }
        Err(join_err) => {
            emit_finished(
                conn,
                req.id,
                false,
                &format!("job interrompido: {join_err}"),
            )
            .await;
        }
    }
}

async fn emit_progress(conn: &Connection, job_id: u64, message: &str, percent: u32) {
    let Ok(ctxt) = SignalContext::new(conn, OBJECT_PATH) else {
        return;
    };
    let _ = Store::job_progress(&ctxt, job_id, message.to_string(), percent).await;
}

async fn emit_finished(conn: &Connection, job_id: u64, success: bool, message: &str) {
    let Ok(ctxt) = SignalContext::new(conn, OBJECT_PATH) else {
        return;
    };
    let _ = Store::job_finished(&ctxt, job_id, success, message.to_string()).await;
}
