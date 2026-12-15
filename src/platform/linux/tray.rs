use snip2pin::i18n::{Message, Text};

pub(super) fn configure(
    builder: tray_icon::TrayIconBuilder,
    _request_menu: impl Fn() + Send + Sync + 'static,
) -> Result<tray_icon::TrayIconBuilder, Message> {
    ensure_host()?;
    let pixels =
        snip2pin::icon::render(snip2pin::icon::Variant::Line, snip2pin::icon::STATUS_SIZE)?;
    Ok(builder.with_icon(super::tray_icon(pixels)?))
}

fn ensure_host() -> Result<(), Message> {
    // KSNI can register without a host. Check once before hiding Home,
    // so desktops without a tray never leave the app inaccessible.
    let connection = zbus::blocking::connection::Builder::session()
        .and_then(|builder| {
            builder
                .method_timeout(std::time::Duration::from_secs(1))
                .build()
        })
        .map_err(|error| error.to_string())?;
    let proxy =
        zbus::blocking::fdo::DBusProxy::new(&connection).map_err(|error| error.to_string())?;
    let name = "org.kde.StatusNotifierWatcher"
        .try_into()
        .map_err(|error: zbus::names::Error| error.to_string())?;
    if !proxy
        .name_has_owner(name)
        .map_err(|error| error.to_string())?
    {
        return Err(Text::NoTrayHost.into());
    }
    Ok(())
}
