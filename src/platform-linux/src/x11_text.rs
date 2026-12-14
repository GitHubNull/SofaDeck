//! X11 Unicode text injection via temporary keysym remapping + XTEST.
//!
//! Prefers unused keycodes and borrows non-modifier, unpressed keycodes when
//! the keymap is full, restoring each borrowed row right after its batch.
//! The clipboard is never touched.

use std::collections::{HashMap, HashSet};
use std::thread;
use std::time::Duration;

use sofadec_platform::{PlatformError, TextInjector};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ConnectionExt, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, Keycode, Keysym, Window,
};
use x11rb::protocol::xtest;
use x11rb::rust_connection::RustConnection;

use crate::x11_window::is_wayland_session;

pub const XK_RETURN: u32 = 0xff0d;
pub const XK_TAB: u32 = 0xff09;
pub const XK_SPACE: u32 = 0x0020;
pub const UNICODE_KEYSYM_BASE: u32 = 0x0100_0000;
const KEYSTROKE_DELAY: Duration = Duration::from_millis(2);
const SCRATCH_KEYCODES: usize = 4;

pub fn unicode_keysym(ch: char) -> u32 {
    match ch {
        '\n' | '\r' => XK_RETURN,
        '\t' => XK_TAB,
        ' '..='~' => u32::from(ch),
        _ => UNICODE_KEYSYM_BASE | u32::from(ch),
    }
}

pub fn find_free_keycodes(
    min_keycode: u8,
    keysyms_per_keycode: u8,
    keysyms: &[Keysym],
    max_count: usize,
) -> Vec<Keycode> {
    let stride = usize::from(keysyms_per_keycode.max(1));
    keysyms
        .chunks(stride)
        .enumerate()
        .filter(|(_, row)| row.iter().all(|&ks| ks == 0))
        .filter_map(|(idx, _)| u8::try_from(idx).ok())
        .map(|offset| min_keycode.saturating_add(offset))
        .take(max_count)
        .collect()
}

pub fn unshifted_keycode_map(
    min_keycode: u8,
    keysyms_per_keycode: u8,
    keysyms: &[Keysym],
) -> HashMap<Keysym, Keycode> {
    let stride = usize::from(keysyms_per_keycode.max(1));
    let mut map = HashMap::new();
    for (idx, row) in keysyms.chunks(stride).enumerate() {
        if let Some(&ks) = row.first()
            && ks != 0
            && let Ok(offset) = u8::try_from(idx)
        {
            map.entry(ks)
                .or_insert_with(|| min_keycode.saturating_add(offset));
        }
    }
    map
}

fn is_keycode_pressed(pressed: &[u8; 32], keycode: Keycode) -> bool {
    let byte = usize::from(keycode / 8);
    let bit = keycode % 8;
    pressed.get(byte).is_some_and(|b| (b >> bit) & 1 != 0)
}

/// Picks keycodes safe to borrow temporarily: unused rows first, then
/// non-modifier, unpressed rows (highest keycodes first), never touching
/// modifier keys or keycodes whose unshifted keysym the text relies on.
pub fn select_scratch_keycodes(
    min_keycode: u8,
    keysyms_per_keycode: u8,
    keysyms: &[Keysym],
    pressed: &[u8; 32],
    modifier_keycodes: &[Keycode],
    protected: &HashSet<Keycode>,
    max_count: usize,
) -> Vec<Keycode> {
    if max_count == 0 {
        return Vec::new();
    }
    let modifiers: HashSet<Keycode> = modifier_keycodes.iter().copied().collect();
    let is_safe = |keycode: Keycode| {
        !protected.contains(&keycode)
            && !modifiers.contains(&keycode)
            && !is_keycode_pressed(pressed, keycode)
    };
    let mut chosen: Vec<Keycode> =
        find_free_keycodes(min_keycode, keysyms_per_keycode, keysyms, usize::MAX)
            .into_iter()
            .filter(|&keycode| is_safe(keycode))
            .take(max_count)
            .collect();
    if chosen.len() >= max_count {
        return chosen;
    }
    let stride = usize::from(keysyms_per_keycode.max(1));
    let mut fallback = Vec::new();
    for (idx, row) in keysyms.chunks(stride).enumerate().rev() {
        let Ok(offset) = u8::try_from(idx) else {
            continue;
        };
        let keycode = min_keycode.saturating_add(offset);
        if chosen.contains(&keycode)
            || protected.contains(&keycode)
            || modifiers.contains(&keycode)
            || is_keycode_pressed(pressed, keycode)
        {
            continue;
        }
        if row.iter().all(|&ks| ks == 0) {
            chosen.push(keycode);
        } else {
            fallback.push(keycode);
        }
        if chosen.len() >= max_count {
            return chosen;
        }
    }
    for keycode in fallback {
        if chosen.len() >= max_count {
            break;
        }
        chosen.push(keycode);
    }
    chosen
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Existing(Keycode),
    Remap { keycode: Keycode, keysym: Keysym },
}

pub fn plan_text(
    text: &str,
    min_keycode: u8,
    keysyms_per_keycode: u8,
    keysyms: &[Keysym],
) -> Result<Vec<KeyAction>, PlatformError> {
    let existing = unshifted_keycode_map(min_keycode, keysyms_per_keycode, keysyms);
    let protected: HashSet<Keycode> = existing.values().copied().collect();
    let scratch = select_scratch_keycodes(
        min_keycode,
        keysyms_per_keycode,
        keysyms,
        &[0u8; 32],
        &[],
        &protected,
        SCRATCH_KEYCODES,
    );
    plan_text_with_scratch(text, min_keycode, keysyms_per_keycode, keysyms, &scratch)
}

pub fn plan_text_with_scratch(
    text: &str,
    min_keycode: u8,
    keysyms_per_keycode: u8,
    keysyms: &[Keysym],
    scratch: &[Keycode],
) -> Result<Vec<KeyAction>, PlatformError> {
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let existing = unshifted_keycode_map(min_keycode, keysyms_per_keycode, keysyms);
    let needs_remap = text.chars().any(|ch| {
        let keysym = unicode_keysym(ch);
        keysym >= UNICODE_KEYSYM_BASE || !existing.contains_key(&keysym)
    });
    if needs_remap && scratch.is_empty() {
        return Err(PlatformError::Other(
            "X11 键盘映射没有可安全借用的键码，无法注入 Unicode 文字".into(),
        ));
    }
    let mut assigned: HashMap<Keysym, Keycode> = HashMap::new();
    let mut next_slot = 0usize;
    let mut actions = Vec::new();
    for ch in text.chars() {
        let keysym = unicode_keysym(ch);
        if keysym < UNICODE_KEYSYM_BASE
            && let Some(&keycode) = existing.get(&keysym)
        {
            actions.push(KeyAction::Existing(keycode));
            continue;
        }
        let keycode = if let Some(&kc) = assigned.get(&keysym) {
            kc
        } else {
            let kc = scratch[next_slot % scratch.len()];
            next_slot += 1;
            assigned.insert(keysym, kc);
            kc
        };
        actions.push(KeyAction::Remap { keycode, keysym });
    }
    Ok(actions)
}

pub struct X11TextInjector {
    conn: RustConnection,
    root: Window,
    min_keycode: u8,
    keysyms_per_keycode: u8,
    borrowed: Vec<(Keycode, Vec<Keysym>)>,
}

impl X11TextInjector {
    pub fn connect() -> Result<Self, PlatformError> {
        if is_wayland_session() {
            return Err(PlatformError::DisplayUnavailable(
                "Wayland 会话不支持 X11 Unicode 上屏".into(),
            ));
        }
        let (conn, screen_num) = RustConnection::connect(None)
            .map_err(|err| PlatformError::DisplayUnavailable(err.to_string()))?;
        xtest::get_version(&conn, 2, 2)
            .map_err(map_x11)?
            .reply()
            .map_err(map_x11)?;
        let setup = conn.setup();
        Ok(Self {
            root: setup.roots[screen_num].root,
            min_keycode: setup.min_keycode,
            conn,
            keysyms_per_keycode: 1,
            borrowed: Vec::new(),
        })
    }

    fn remap_unsynced(
        &self,
        keycode: Keycode,
        keysyms_per_keycode: u8,
        keysym: Keysym,
    ) -> Result<x11rb::cookie::VoidCookie<'_, RustConnection>, PlatformError> {
        let mut row = vec![0u32; usize::from(keysyms_per_keycode.max(1))];
        row[0] = keysym;
        self.conn
            .change_keyboard_mapping(1, keycode, keysyms_per_keycode, &row)
            .map_err(map_x11)
    }

    fn restore_borrowed(&mut self) -> Result<(), PlatformError> {
        if self.borrowed.is_empty() {
            return Ok(());
        }
        let borrowed = std::mem::take(&mut self.borrowed);
        let mut last_cookie = None;
        for (keycode, row) in &borrowed {
            let cookie = self
                .conn
                .change_keyboard_mapping(1, *keycode, self.keysyms_per_keycode, row)
                .map_err(map_x11)?;
            last_cookie = Some(cookie);
        }
        self.conn.flush().map_err(map_x11)?;
        if let Some(cookie) = last_cookie {
            cookie.check().map_err(map_x11)?;
        }
        Ok(())
    }

    fn tap_keycode(&self, keycode: Keycode) -> Result<(), PlatformError> {
        let mut last_cookie = None;
        for event_type in [KEY_PRESS_EVENT, KEY_RELEASE_EVENT] {
            last_cookie = Some(
                xtest::fake_input(&self.conn, event_type, keycode, 0, self.root, 0, 0, 0)
                    .map_err(map_x11)?,
            );
        }
        self.conn.flush().map_err(map_x11)?;
        if let Some(cookie) = last_cookie {
            cookie.check().map_err(map_x11)?;
        }
        Ok(())
    }

    fn type_remap_batch(
        &mut self,
        batch: &[(Keycode, Keysym)],
        keysyms: &[Keysym],
    ) -> Result<(), PlatformError> {
        let stride = usize::from(self.keysyms_per_keycode.max(1));
        for &(keycode, _) in batch {
            let offset = usize::from(keycode.saturating_sub(self.min_keycode)) * stride;
            let original = keysyms.get(offset..offset + stride).unwrap_or(&[]).to_vec();
            if !self.borrowed.iter().any(|(kc, _)| *kc == keycode) {
                self.borrowed.push((keycode, original));
            }
        }
        {
            let mut last_cookie = None;
            for &(keycode, keysym) in batch {
                last_cookie =
                    Some(self.remap_unsynced(keycode, self.keysyms_per_keycode, keysym)?);
            }
            self.conn.flush().map_err(map_x11)?;
            if let Some(cookie) = last_cookie {
                cookie.check().map_err(map_x11)?;
            }
        }
        for &(keycode, _) in batch {
            self.tap_keycode(keycode)?;
            thread::sleep(KEYSTROKE_DELAY);
        }
        self.restore_borrowed()
    }
}

impl TextInjector for X11TextInjector {
    fn type_text(&mut self, text: &str) -> Result<(), PlatformError> {
        self.restore_borrowed()?;
        if text.is_empty() {
            return Ok(());
        }
        let setup = self.conn.setup();
        let min_keycode = setup.min_keycode;
        let count = setup
            .max_keycode
            .saturating_sub(min_keycode)
            .saturating_add(1);
        let reply = self
            .conn
            .get_keyboard_mapping(min_keycode, count)
            .map_err(map_x11)?
            .reply()
            .map_err(map_x11)?;
        self.min_keycode = min_keycode;
        self.keysyms_per_keycode = reply.keysyms_per_keycode;
        let keysyms = reply.keysyms;

        let existing = unshifted_keycode_map(min_keycode, reply.keysyms_per_keycode, &keysyms);
        let mut needed_unique = Vec::new();
        let mut protected = HashSet::new();
        for ch in text.chars() {
            let keysym = unicode_keysym(ch);
            if keysym < UNICODE_KEYSYM_BASE
                && let Some(&kc) = existing.get(&keysym)
            {
                protected.insert(kc);
            } else if !needed_unique.contains(&keysym) {
                needed_unique.push(keysym);
            }
        }

        let scratch = if needed_unique.is_empty() {
            Vec::new()
        } else {
            let pressed = self
                .conn
                .query_keymap()
                .map_err(map_x11)?
                .reply()
                .map_err(map_x11)?
                .keys;
            let modifiers = self
                .conn
                .get_modifier_mapping()
                .map_err(map_x11)?
                .reply()
                .map_err(map_x11)?
                .keycodes;
            select_scratch_keycodes(
                min_keycode,
                reply.keysyms_per_keycode,
                &keysyms,
                &pressed,
                &modifiers,
                &protected,
                SCRATCH_KEYCODES.min(needed_unique.len()),
            )
        };

        let actions = plan_text_with_scratch(
            text,
            min_keycode,
            reply.keysyms_per_keycode,
            &keysyms,
            &scratch,
        )?;
        let mut actions = actions.into_iter().peekable();
        while let Some(action) = actions.next() {
            let first = match action {
                KeyAction::Existing(keycode) => {
                    self.tap_keycode(keycode)?;
                    thread::sleep(KEYSTROKE_DELAY);
                    continue;
                }
                KeyAction::Remap { keycode, keysym } => (keycode, keysym),
            };
            let mut batch = vec![first];
            while batch.len() < scratch.len().max(1) {
                match actions.peek() {
                    Some(KeyAction::Remap { keycode, keysym }) => {
                        batch.push((*keycode, *keysym));
                        actions.next();
                    }
                    _ => break,
                }
            }
            self.type_remap_batch(&batch, &keysyms)?;
        }
        Ok(())
    }
}

impl Drop for X11TextInjector {
    fn drop(&mut self) {
        let _ = self.restore_borrowed();
    }
}

fn map_x11(err: impl std::fmt::Display) -> PlatformError {
    PlatformError::DisplayUnavailable(err.to_string())
}
