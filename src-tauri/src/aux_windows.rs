use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

#[tauri::command]
pub async fn auxiliar(
    app: AppHandle,
    caller: WebviewWindow,
    tipo: String,
    abrir: bool,
) -> Result<(), String> {
    if caller.label() != "main" {
        return Err("Somente a janela principal pode gerenciar janelas auxiliares.".into());
    }
    let (titulo, largura, altura, minima) = match tipo.as_str() {
        "call" => ("μChat · Roda de conversa", 960.0, 660.0, 640.0),
        "configuracoes" => ("μChat · Configurações", 480.0, 650.0, 360.0),
        _ => return Err("Janela auxiliar desconhecida.".into()),
    };
    let resultado = if let Some(janela) = app.get_webview_window(&tipo) {
        if abrir {
            janela.unminimize().and_then(|_| janela.set_focus())
        } else {
            janela.destroy().and_then(|_| {
                if tipo == "call" {
                    caller.set_focus()
                } else {
                    Ok(())
                }
            })
        }
    } else if abrir {
        let mut builder =
            WebviewWindowBuilder::new(&app, &tipo, WebviewUrl::App("index.html".into()))
                .title(titulo)
                .decorations(tipo != "call")
                .inner_size(largura, altura)
                .min_inner_size(minima, 480.0);
        if let (Ok(pos), Ok(size), Ok(Some(monitor))) = (
            caller.outer_position(),
            caller.outer_size(),
            caller.current_monitor(),
        ) {
            let scale = monitor.scale_factor();
            let work = monitor.work_area();
            let direita = pos.x as f64 + size.width as f64 + 12.0 * scale;
            let esquerda = pos.x as f64 - (largura + 12.0) * scale;
            let limite = work.position.x as f64 + work.size.width as f64;
            let x = if direita + largura * scale <= limite {
                Some(direita)
            } else if esquerda >= work.position.x as f64 {
                Some(esquerda)
            } else {
                None
            };
            if let Some(x) = x {
                let topo = work.position.y as f64;
                let y = (pos.y as f64).clamp(
                    topo,
                    (topo + work.size.height as f64 - altura * scale).max(topo),
                );
                builder = builder.position(x / scale, y / scale);
            } else {
                builder = builder.center();
            }
        } else {
            builder = builder.center();
        }
        builder.build().map(|_| ())
    } else {
        Ok(())
    };
    resultado.map_err(|erro| erro.to_string())
}

pub fn evento(janela: &tauri::Window, evento: &tauri::WindowEvent) {
    match (janela.label(), evento) {
        ("call", tauri::WindowEvent::Destroyed) => {
            let _ = janela
                .app_handle()
                .emit_to("main", "auxiliar-fechada", janela.label());
        }
        ("main", tauri::WindowEvent::Destroyed) => janela.app_handle().exit(0),
        _ => (),
    }
}
