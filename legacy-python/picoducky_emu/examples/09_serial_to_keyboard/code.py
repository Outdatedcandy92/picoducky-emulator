# Type a line in the Serial tab: the PicoDucky types it on the computer.
# Open Notepad first (or use the button: it opens Run + Notepad for you).
import time
import board
import digitalio
import usb_hid
from adafruit_hid.keyboard import Keyboard
from adafruit_hid.keyboard_layout_us import KeyboardLayoutUS
from adafruit_hid.keycode import Keycode

kbd = Keyboard(usb_hid.devices)
layout = KeyboardLayoutUS(kbd)
button = digitalio.DigitalInOut(board.GP11)
button.switch_to_input(pull=digitalio.Pull.UP)

print("Press the button to open Notepad.")
while button.value:
    time.sleep(0.02)
kbd.send(Keycode.GUI, Keycode.R)
time.sleep(0.4)
layout.write("notepad\n")
time.sleep(1.2)

while True:
    text = input("Text to type> ")
    layout.write(text + "\n")
