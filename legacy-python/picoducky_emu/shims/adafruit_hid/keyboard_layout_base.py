"""``adafruit_hid.keyboard_layout_base.KeyboardLayoutBase``."""
from .. import _ctx
from .keycode import Keycode


class KeyboardLayoutBase:
    SHIFT_FLAG = 0x80
    ALTGR_FLAG = 0x80
    SHIFT_CODEPOINT = 0xE1
    RIGHT_ALT_CODEPOINT = 0xE6
    ASCII_TO_KEYCODE = ()
    NEED_ALTGR = ""
    HIGHER_ASCII = {}
    COMBINED_KEYS = {}

    def __init__(self, keyboard):
        self.keyboard = keyboard

    def _write(self, keycode, altgr=False):
        if altgr:
            self.keyboard.press(self.RIGHT_ALT_CODEPOINT)
        self.keyboard.press(keycode)
        self.keyboard.release_all()

    def write(self, string, delay=None):
        for char in string:
            keycode = self._char_to_keycode(char)
            if keycode & self.SHIFT_FLAG:
                keycode &= ~self.SHIFT_FLAG
                self.keyboard.press(self.SHIFT_CODEPOINT)
            self.keyboard.press(keycode)
            self.keyboard.release_all()
            if delay is not None:
                _ctx.current().sleep(delay)

    def keycodes(self, char):
        keycode = self._char_to_keycode(char)
        if keycode & self.SHIFT_FLAG:
            return (self.SHIFT_CODEPOINT, keycode & ~self.SHIFT_FLAG)
        return (keycode,)

    def _above128char_to_keycode(self, char):
        if ord(char) in self.HIGHER_ASCII:
            return self.HIGHER_ASCII[ord(char)]
        if char in self.HIGHER_ASCII:
            return self.HIGHER_ASCII[char]
        return 0

    def _char_to_keycode(self, char):
        char_val = ord(char)
        if char_val >= len(self.ASCII_TO_KEYCODE):
            keycode = self._above128char_to_keycode(char)
        else:
            keycode = self.ASCII_TO_KEYCODE[char_val]
        if keycode == 0:
            raise ValueError("No keycode available for character {letter} ({num}/0x{num:02x}).".format(letter=repr(char), num=char_val))
        return keycode
