use snip2pin::i18n::{Message, Text};
use zbus::fdo::Error::{NameHasNoOwner, ServiceUnknown};

pub(super) fn configure(
    builder: tray_icon::TrayIconBuilder,
    _request_menu: impl Fn() + Send + Sync + 'static,
) -> Result<tray_icon::TrayIconBuilder, Message> {
    match zbus::block_on(has_tray_host()) {
        Ok(true) => {}
        Ok(false) | Err(ServiceUnknown(_) | NameHasNoOwner(_)) => {
            return Err(Text::NoTrayHost.into());
        }
        Err(error) => return Err(error.to_string().into()),
    }
    let pixels =
        snip2pin::icon::render(snip2pin::icon::Variant::Line, snip2pin::icon::STATUS_SIZE)?;
    Ok(builder.with_icon(super::tray_icon(pixels)?))
}

// A running watcher can accept registrations without a panel to display them.
async fn has_tray_host() -> zbus::fdo::Result<bool> {
    const WATCHER: &str = "org.kde.StatusNotifierWatcher";

    let connection = zbus::connection::Builder::session()
        .method_timeout(std::time::Duration::from_secs(1))
        .build()
        .await?;
    let watcher = zbus::proxy::Builder::<zbus::Proxy>::new(&connection)
        .destination(WATCHER)
        .path("/StatusNotifierWatcher")
        .interface(WATCHER)
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await?;
    watcher
        .get_property("IsStatusNotifierHostRegistered")
        .await
        .map_err(Into::into)
}
