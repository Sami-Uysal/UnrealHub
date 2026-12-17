use crate::{Code, Error, jobs::Control};
use std::{
    env, io,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

pub const WINDOW_COMMAND: [&str; 2] = ["epic", "sign-in-window"];

pub fn ask_code(control: &Control) -> Result<Option<String>, Error> {
    let failed = |error: io::Error| Error::new(Code::LaunchFailed, "", error);
    let program = env::current_exe().map_err(failed)?;
    let mut child = Command::new(program)
        .args(WINDOW_COMMAND)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    while child.try_wait().map_err(failed)?.is_none() {
        if let Err(cancelled) = control.check() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(cancelled);
        }
        thread::sleep(Duration::from_millis(50));
    }
    let output = child.wait_with_output().map_err(failed)?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(Error::new(Code::LaunchFailed, "", detail.trim()));
    }
    let page = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok((!page.is_empty()).then_some(page))
}

#[cfg(not(windows))]
pub fn show_window(_: &str) -> Result<String, String> {
    Err("the sign-in window is only available on Windows".into())
}

#[cfg(windows)]
pub use native::show_window;

#[cfg(windows)]
mod native {
    use std::env;
    use winit::{
        application::ApplicationHandler,
        dpi::LogicalSize,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
        platform::windows::EventLoopBuilderExtWindows,
        window::{Icon, Window, WindowId},
    };
    use wry::{WebContext, WebView, WebViewBuilder};

    const PAGE: &str = "https://www.epicgames.com/id/api/redirect";
    const LIMIT: usize = 2048;
    const SCRIPT: &str = "if (location.origin + location.pathname === 'https://www.epicgames.com/id/api/redirect')
        addEventListener('DOMContentLoaded', () => window.ipc.postMessage(document.body.innerText));";

    struct SignIn {
        address: String,
        proxy: EventLoopProxy<String>,
        context: WebContext,
        view: Option<WebView>,
        window: Option<Window>,
        result: Result<String, String>,
    }

    impl SignIn {
        fn open(&mut self, events: &ActiveEventLoop) -> Result<(), String> {
            let icon = image::load_from_memory(include_bytes!("../../assets/icon.png"))
                .ok()
                .map(image::DynamicImage::into_rgba8)
                .and_then(|icon| {
                    let (width, height) = icon.dimensions();
                    Icon::from_rgba(icon.into_raw(), width, height).ok()
                });
            let options = Window::default_attributes()
                .with_title("UnrealHub - Epic Games")
                .with_window_icon(icon)
                .with_inner_size(LogicalSize::new(560.0, 780.0));
            let window = events
                .create_window(options)
                .map_err(|error| error.to_string())?;
            let proxy = self.proxy.clone();
            let view = WebViewBuilder::new_with_web_context(&mut self.context)
                .with_incognito(true)
                .with_initialization_script(SCRIPT)
                .with_ipc_handler(move |request| {
                    if is_result_page(&request.uri().to_string()) {
                        let text = request.body().chars().take(LIMIT).collect();
                        let _ = proxy.send_event(text);
                    }
                })
                .with_url(&self.address)
                .build(&window)
                .map_err(|error| error.to_string())?;
            self.view = Some(view);
            self.window = Some(window);
            Ok(())
        }
    }

    impl ApplicationHandler<String> for SignIn {
        fn resumed(&mut self, events: &ActiveEventLoop) {
            if self.window.is_none()
                && let Err(error) = self.open(events)
            {
                self.result = Err(error);
                events.exit();
            }
        }

        fn user_event(&mut self, events: &ActiveEventLoop, page: String) {
            self.result = Ok(page);
            events.exit();
        }

        fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            if matches!(event, WindowEvent::CloseRequested) {
                events.exit();
            }
        }
    }

    fn is_result_page(address: &str) -> bool {
        address.split(['?', '#']).next() == Some(PAGE)
    }

    pub fn show_window(address: &str) -> Result<String, String> {
        let events = EventLoop::<String>::with_user_event()
            .with_any_thread(true)
            .build()
            .map_err(|error| error.to_string())?;
        events.set_control_flow(ControlFlow::Wait);
        let mut sign_in = SignIn {
            address: address.into(),
            proxy: events.create_proxy(),
            context: WebContext::new(Some(env::temp_dir().join("UnrealHub-sign-in"))),
            view: None,
            window: None,
            result: Ok(String::new()),
        };
        events
            .run_app(&mut sign_in)
            .map_err(|error| error.to_string())?;
        sign_in.result
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_the_result_page_of_epic_is_trusted() {
            assert!(SCRIPT.contains(PAGE));
            assert!(is_result_page(PAGE));
            assert!(is_result_page(&format!("{PAGE}?clientId=1")));
            for address in [
                "https://www.epicgames.com/id/login",
                "http://www.epicgames.com/id/api/redirect",
                "https://www.epicgames.com.example.org/id/api/redirect",
                "https://example.org/?https://www.epicgames.com/id/api/redirect",
                "https://www.epicgames.com/id/api/redirect/x",
            ] {
                assert!(!is_result_page(address), "{address}");
            }
        }

        #[test]
        #[ignore = "opens a window and contacts Epic without an account"]
        fn reads_the_result_page_of_epic() {
            let address = format!(
                "{PAGE}?clientId={}&responseType=code",
                crate::epic::auth::CLIENT_ID
            );
            let page = show_window(&address).unwrap();
            assert!(page.contains("\"authorizationCode\""), "unexpected page");
            assert!(page.contains("null"), "this private window was signed in");
        }
    }
}
