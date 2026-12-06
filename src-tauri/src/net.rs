use std::time::Duration;

enum Route {
    #[cfg(not(target_os = "macos"))]
    SystemDefault,
    Direct,
    Proxy(String),
}

pub fn http_client_for(url: &str) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(120));
    match route_for(url)? {
        #[cfg(not(target_os = "macos"))]
        Route::SystemDefault => {}
        Route::Direct => {
            builder = builder.no_proxy();
        }
        Route::Proxy(proxy) => {
            let proxy = reqwest::Proxy::all(proxy).map_err(|err| format!("系统代理无效：{err}"))?;
            builder = builder.proxy(proxy);
        }
    }
    builder.build().map_err(|err| err.to_string())
}

pub fn describe_error(err: &reqwest::Error) -> String {
    let mut detail = err.to_string();
    let mut source = std::error::Error::source(err);
    let mut depth = 0;
    while let Some(inner) = source {
        if depth == 3 {
            break;
        }
        detail.push('：');
        detail.push_str(&inner.to_string());
        source = inner.source();
        depth += 1;
    }
    detail
}

fn route_for(url: &str) -> Result<Route, String> {
    #[cfg(target_os = "macos")]
    {
        mac::route_for(url)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = url;
        Ok(Route::SystemDefault)
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::Route;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};

    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFURLRef = *const c_void;
    type CFArrayRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    type CFRunLoopRef = *const c_void;
    type CFRunLoopSourceRef = *const c_void;
    type CFErrorRef = *const c_void;

    #[repr(C)]
    struct StreamContext {
        version: isize,
        info: *mut c_void,
        retain: Option<unsafe extern "C" fn(*const c_void) -> *const c_void>,
        release: Option<unsafe extern "C" fn(*const c_void)>,
        copy_description: Option<unsafe extern "C" fn(*const c_void) -> CFStringRef>,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopDefaultMode: CFStringRef;

        fn CFRelease(cf: CFTypeRef);
        fn CFEqual(a: CFTypeRef, b: CFTypeRef) -> u8;
        fn CFGetTypeID(cf: CFTypeRef) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFURLGetTypeID() -> usize;
        fn CFArrayGetCount(array: CFArrayRef) -> isize;
        fn CFArrayGetValueAtIndex(array: CFArrayRef, idx: isize) -> *const c_void;
        fn CFDictionaryGetValue(dict: CFDictionaryRef, key: *const c_void) -> *const c_void;
        fn CFStringGetCString(
            value: CFStringRef,
            buffer: *mut i8,
            size: isize,
            encoding: u32,
        ) -> u8;
        fn CFURLCreateWithBytes(
            allocator: *const c_void,
            bytes: *const u8,
            length: isize,
            encoding: u32,
            base: CFURLRef,
        ) -> CFURLRef;
        fn CFURLGetString(url: CFURLRef) -> CFStringRef;
        fn CFNumberGetValue(number: *const c_void, kind: isize, value: *mut i32) -> u8;
        fn CFErrorCopyDescription(error: CFErrorRef) -> CFStringRef;
        fn CFRunLoopGetCurrent() -> CFRunLoopRef;
        fn CFRunLoopAddSource(run_loop: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
        fn CFRunLoopRemoveSource(
            run_loop: CFRunLoopRef,
            source: CFRunLoopSourceRef,
            mode: CFStringRef,
        );
        fn CFRunLoopRunInMode(mode: CFStringRef, seconds: f64, return_after_source: u8) -> i32;
        fn CFRunLoopStop(run_loop: CFRunLoopRef);
    }

    #[link(name = "CFNetwork", kind = "framework")]
    unsafe extern "C" {
        static kCFProxyTypeKey: CFStringRef;
        static kCFProxyTypeNone: CFStringRef;
        static kCFProxyTypeHTTP: CFStringRef;
        static kCFProxyTypeHTTPS: CFStringRef;
        static kCFProxyTypeSOCKS: CFStringRef;
        static kCFProxyTypeAutoConfigurationURL: CFStringRef;
        static kCFProxyHostNameKey: CFStringRef;
        static kCFProxyPortNumberKey: CFStringRef;
        static kCFProxyAutoConfigurationURLKey: CFStringRef;

        fn CFNetworkCopySystemProxySettings() -> CFDictionaryRef;
        fn CFNetworkCopyProxiesForURL(url: CFURLRef, settings: CFDictionaryRef) -> CFArrayRef;
        fn CFNetworkExecuteProxyAutoConfigurationURL(
            pac: CFURLRef,
            target: CFURLRef,
            callback: unsafe extern "C" fn(*mut c_void, CFArrayRef, CFErrorRef),
            context: *mut StreamContext,
        ) -> CFRunLoopSourceRef;
    }

    const UTF8: u32 = 0x0800_0100;

    struct Release(CFTypeRef);
    impl Drop for Release {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) }
            }
        }
    }

    struct PacOut {
        done: bool,
        route: Route,
        error: Option<String>,
    }

    fn resolved_cache() -> &'static Mutex<HashMap<String, Route>> {
        static CACHE: OnceLock<Mutex<HashMap<String, Route>>> = OnceLock::new();
        CACHE.get_or_init(|| Mutex::new(HashMap::new()))
    }

    pub(super) fn route_for(url: &str) -> Result<Route, String> {
        let Some(host) = host_of(url) else {
            return Ok(Route::Direct);
        };
        {
            let guard = resolved_cache()
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if let Some(route) = guard.get(&host) {
                return Ok(clone_route(route));
            }
        }
        let route = resolve(url)?;
        resolved_cache()
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .insert(host, clone_route(&route));
        Ok(route)
    }

    fn clone_route(route: &Route) -> Route {
        match route {
            #[cfg(not(target_os = "macos"))]
            Route::SystemDefault => Route::SystemDefault,
            Route::Direct => Route::Direct,
            Route::Proxy(proxy) => Route::Proxy(proxy.clone()),
        }
    }

    fn host_of(url: &str) -> Option<String> {
        let rest = url.split_once("://")?.1;
        let host = rest.split(['/', '?', ':']).next()?.trim();
        if host.is_empty() {
            None
        } else {
            Some(host.to_ascii_lowercase())
        }
    }

    fn resolve(url: &str) -> Result<Route, String> {
        let target = cf_url(url)?;
        let _target = Release(target);
        let settings = unsafe { CFNetworkCopySystemProxySettings() };
        if settings.is_null() {
            return Ok(Route::Direct);
        }
        let _settings = Release(settings);
        let proxies = unsafe { CFNetworkCopyProxiesForURL(target, settings) };
        if proxies.is_null() {
            return Ok(Route::Direct);
        }
        let _proxies = Release(proxies);
        match read_proxies(proxies, true)? {
            Found::Direct => Ok(Route::Direct),
            Found::Proxy(proxy) => Ok(Route::Proxy(proxy)),
            Found::Pac(pac) => execute_pac(&pac, target),
        }
    }

    enum Found {
        Direct,
        Proxy(String),
        Pac(String),
    }

    fn execute_pac(pac: &str, target: CFURLRef) -> Result<Route, String> {
        let pac_url = cf_url(pac)?;
        let _pac_url = Release(pac_url);
        let mut out = PacOut {
            done: false,
            route: Route::Direct,
            error: None,
        };
        let mut context = StreamContext {
            version: 0,
            info: &mut out as *mut PacOut as *mut c_void,
            retain: None,
            release: None,
            copy_description: None,
        };
        let source = unsafe {
            CFNetworkExecuteProxyAutoConfigurationURL(pac_url, target, pac_callback, &mut context)
        };
        if source.is_null() {
            return Err("无法执行系统代理脚本".into());
        }
        let _source = Release(source);
        unsafe {
            let run_loop = CFRunLoopGetCurrent();
            CFRunLoopAddSource(run_loop, source, kCFRunLoopDefaultMode);
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 8.0, 0);
            CFRunLoopRemoveSource(run_loop, source, kCFRunLoopDefaultMode);
        }
        if let Some(error) = out.error {
            return Err(format!("无法读取系统代理：{error}"));
        }
        if !out.done {
            return Err("读取系统代理超时".into());
        }
        Ok(out.route)
    }

    unsafe extern "C" fn pac_callback(client: *mut c_void, proxies: CFArrayRef, error: CFErrorRef) {
        if client.is_null() {
            CFRunLoopStop(CFRunLoopGetCurrent());
            return;
        }
        let out = &mut *(client as *mut PacOut);
        out.done = true;
        if !error.is_null() {
            let desc = CFErrorCopyDescription(error);
            out.error = cf_string(desc).or_else(|| Some("系统代理脚本执行失败".into()));
            if !desc.is_null() {
                CFRelease(desc);
            }
        } else {
            match read_proxies(proxies, false) {
                Ok(Found::Direct) => out.route = Route::Direct,
                Ok(Found::Proxy(proxy)) => out.route = Route::Proxy(proxy),
                Ok(Found::Pac(_)) => out.error = Some("系统代理脚本没有给出可用代理".into()),
                Err(err) => out.error = Some(err),
            }
        }
        CFRunLoopStop(CFRunLoopGetCurrent());
    }

    fn read_proxies(proxies: CFArrayRef, allow_pac: bool) -> Result<Found, String> {
        if proxies.is_null() {
            return Ok(Found::Direct);
        }
        let count = unsafe { CFArrayGetCount(proxies) };
        for index in 0..count {
            let dict = unsafe { CFArrayGetValueAtIndex(proxies, index) };
            if dict.is_null() {
                continue;
            }
            let kind = unsafe { CFDictionaryGetValue(dict, kCFProxyTypeKey) };
            if unsafe { same(kind, kCFProxyTypeNone) } {
                return Ok(Found::Direct);
            }
            if unsafe { same(kind, kCFProxyTypeAutoConfigurationURL) } {
                if !allow_pac {
                    return Err("系统代理脚本没有给出可用代理".into());
                }
                let pac = unsafe { CFDictionaryGetValue(dict, kCFProxyAutoConfigurationURLKey) };
                let pac = cf_url_or_string(pac).ok_or("系统代理脚本地址无效")?;
                return Ok(Found::Pac(pac));
            }
            let scheme = if unsafe { same(kind, kCFProxyTypeSOCKS) } {
                "socks5"
            } else if unsafe { same(kind, kCFProxyTypeHTTPS) } {
                "https"
            } else if unsafe { same(kind, kCFProxyTypeHTTP) } {
                "http"
            } else {
                continue;
            };
            let host = cf_string(unsafe { CFDictionaryGetValue(dict, kCFProxyHostNameKey) });
            let Some(host) = host.filter(|value| !value.is_empty()) else {
                continue;
            };
            let port = cf_port(unsafe { CFDictionaryGetValue(dict, kCFProxyPortNumberKey) });
            return Ok(Found::Proxy(proxy_url(scheme, &host, port)));
        }
        Ok(Found::Direct)
    }

    fn proxy_url(scheme: &str, host: &str, port: Option<i32>) -> String {
        let host = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]")
        } else {
            host.to_string()
        };
        match port {
            Some(port) if port > 0 => format!("{scheme}://{host}:{port}"),
            _ => format!("{scheme}://{host}"),
        }
    }

    fn cf_url(value: &str) -> Result<CFURLRef, String> {
        let url = unsafe {
            CFURLCreateWithBytes(
                std::ptr::null(),
                value.as_ptr(),
                value.len() as isize,
                UTF8,
                std::ptr::null(),
            )
        };
        if url.is_null() {
            Err("代理地址无效".into())
        } else {
            Ok(url)
        }
    }

    fn same(left: *const c_void, right: *const c_void) -> bool {
        !left.is_null() && !right.is_null() && unsafe { CFEqual(left, right) } != 0
    }

    fn cf_port(value: *const c_void) -> Option<i32> {
        if value.is_null() {
            return None;
        }
        let mut port = 0i32;
        let ok = unsafe { CFNumberGetValue(value, 3, &mut port) };
        if ok == 0 { None } else { Some(port) }
    }

    fn cf_url_or_string(value: *const c_void) -> Option<String> {
        if value.is_null() {
            return None;
        }
        let type_id = unsafe { CFGetTypeID(value) };
        if type_id == unsafe { CFURLGetTypeID() } {
            cf_string(unsafe { CFURLGetString(value) })
        } else if type_id == unsafe { CFStringGetTypeID() } {
            cf_string(value)
        } else {
            None
        }
    }

    fn cf_string(value: CFStringRef) -> Option<String> {
        if value.is_null() {
            return None;
        }
        let mut buf = [0u8; 1024];
        let ok = unsafe {
            CFStringGetCString(
                value,
                buf.as_mut_ptr() as *mut i8,
                buf.len() as isize,
                UTF8,
            )
        };
        if ok == 0 {
            return None;
        }
        let len = buf.iter().position(|byte| *byte == 0).unwrap_or(buf.len());
        Some(String::from_utf8_lossy(&buf[..len]).into_owned())
    }
}
