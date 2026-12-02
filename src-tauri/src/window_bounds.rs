use serde::Deserialize;

#[derive(Clone, Copy, Deserialize)]
pub struct LogicalBounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Default)]
struct PhysicalInsets {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

struct PhysicalBounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

fn physical_window_bounds(
    bounds: LogicalBounds,
    scale: f64,
    insets: PhysicalInsets,
) -> Result<PhysicalBounds, String> {
    let invalid = || "invalid window geometry".to_string();
    if ![bounds.x, bounds.y, bounds.width, bounds.height, scale]
        .iter()
        .all(|v| v.is_finite())
        || scale <= 0.0
        || bounds.width <= 0.0
        || bounds.height <= 0.0
    {
        return Err(invalid());
    }
    let integer = |v: f64| {
        let value = v.round();
        if value.is_finite() && value >= f64::from(i32::MIN) && value <= f64::from(i32::MAX) {
            Ok(value as i32)
        } else {
            Err(invalid())
        }
    };
    let result = PhysicalBounds {
        x: integer(bounds.x * scale)?,
        y: integer(bounds.y * scale)?,
        width: integer(bounds.width * scale + f64::from(insets.left) + f64::from(insets.right))?,
        height: integer(bounds.height * scale + f64::from(insets.top) + f64::from(insets.bottom))?,
    };
    if result.width <= 0
        || result.height <= 0
        || result.x.checked_add(result.width).is_none()
        || result.y.checked_add(result.height).is_none()
    {
        return Err(invalid());
    }
    Ok(result)
}

#[cfg(windows)]
fn apply_windows(window: &tauri::WebviewWindow, bounds: LogicalBounds) -> Result<(), String> {
    use windows::Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::{
            GetClientRect, GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
        },
    };
    let hwnd = HWND(window.hwnd().map_err(|e| e.to_string())?.0);
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let mut outer = RECT::default();
    let mut client = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut outer).map_err(|e| e.to_string())?;
        GetClientRect(hwnd, &mut client).map_err(|e| e.to_string())?;
        let mut origin = POINT {
            x: client.left,
            y: client.top,
        };
        if !ClientToScreen(hwnd, &mut origin).as_bool() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let physical = physical_window_bounds(
            bounds,
            scale,
            PhysicalInsets {
                left: origin.x - outer.left,
                top: origin.y - outer.top,
                right: outer.right - origin.x - (client.right - client.left),
                bottom: outer.bottom - origin.y - (client.bottom - client.top),
            },
        )?;
        SetWindowPos(
            hwnd,
            None,
            physical.x,
            physical.y,
            physical.width,
            physical.height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
        .map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub async fn set_window_bounds(
    window: tauri::WebviewWindow,
    bounds: LogicalBounds,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let current = window.clone();
        window
            .run_on_main_thread(move || {
                let _ = sender.send(apply_windows(&current, bounds));
            })
            .map_err(|e| e.to_string())?;
        receiver.await.map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let physical = physical_window_bounds(
            bounds,
            window.scale_factor().map_err(|e| e.to_string())?,
            PhysicalInsets::default(),
        )?;
        window
            .set_size(tauri::PhysicalSize::new(
                physical.width as u32,
                physical.height as u32,
            ))
            .map_err(|e| e.to_string())?;
        window
            .set_position(tauri::PhysicalPosition::new(physical.x, physical.y))
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_bounds_scale_and_keep_negative_monitor_coordinates() {
        for (scale, expected) in [(1.0, 416), (1.25, 516), (1.5, 616), (2.0, 816)] {
            let result = physical_window_bounds(
                LogicalBounds {
                    x: -100.0,
                    y: 40.0,
                    width: 400.0,
                    height: 700.0,
                },
                scale,
                PhysicalInsets {
                    left: 8,
                    right: 8,
                    top: 0,
                    bottom: 8,
                },
            )
            .unwrap();
            assert_eq!(result.width, expected);
            assert_eq!(result.x, (-100.0 * scale) as i32);
            assert_eq!(result.height, (700.0 * scale) as i32 + 8);
        }
    }

    #[test]
    fn rejects_nonfinite_nonpositive_and_overflowing_geometry() {
        for bad in [f64::NAN, f64::INFINITY, -1.0, 0.0, f64::MAX] {
            assert!(physical_window_bounds(
                LogicalBounds {
                    x: 0.0,
                    y: 0.0,
                    width: bad,
                    height: 700.0
                },
                1.0,
                PhysicalInsets::default(),
            )
            .is_err());
        }
        for bad in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
            assert!(physical_window_bounds(
                LogicalBounds {
                    x: 0.0,
                    y: 0.0,
                    width: 400.0,
                    height: 700.0
                },
                bad,
                PhysicalInsets::default(),
            )
            .is_err());
        }
        for bad in [f64::NAN, f64::INFINITY, f64::MAX] {
            assert!(physical_window_bounds(
                LogicalBounds {
                    x: bad,
                    y: 0.0,
                    width: 400.0,
                    height: 700.0
                },
                1.0,
                PhysicalInsets::default(),
            )
            .is_err());
        }
    }
}
