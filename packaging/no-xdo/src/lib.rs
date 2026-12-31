//! The part of `libxdo` that menus call, doing nothing.

pub struct XDo(());

impl XDo {
    pub fn new(_display: Option<&str>) -> Result<XDo, ()> {
        Err(())
    }

    pub fn send_keysequence(&self, _keys: &str, _delay: u32) -> Result<(), ()> {
        Err(())
    }
}
