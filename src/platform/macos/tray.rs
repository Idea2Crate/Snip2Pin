use snip2pin::i18n::Message;

pub(super) fn configure(
    builder: tray_icon::TrayIconBuilder,
    _request_menu: impl Fn() + Send + Sync + 'static,
) -> Result<tray_icon::TrayIconBuilder, Message> {
    Ok(builder.with_icon_templated(super::tray_icon(snip2pin::icon::status()?)?))
}
