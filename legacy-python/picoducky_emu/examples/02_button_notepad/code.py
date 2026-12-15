# Keyboard emulation (from the PicoDucky docs).
# Press the PicoDucky's button: it opens Run (Win+R), launches Notepad and types a message.
# Try "Slow PC" in the Virtual PC panel to see what happens when the delays are too short!
import time
import board
import digitalio
import usb_hid
from adafruit_hid.keyboard import Keyboard
from adafruit_hid.keyboard_layout_us import KeyboardLayoutUS
from adafruit_hid.keycode import Keycode

button = digitalio.DigitalInOut(board.GP11)
button.switch_to_input(pull=digitalio.Pull.UP)

keyboard = Keyboard(usb_hid.devices)
layout = KeyboardLayoutUS(keyboard)

print("Ready! Press the button on the PicoDucky.")

while True:
    if not button.value:  # pressed (button pulls GP11 to GND)
        keyboard.send(Keycode.WINDOWS, Keycode.R)  # Open Run dialog
        time.sleep(0.3)
        layout.write("notepad\n")
        time.sleep(1)
        layout.write("Hello from PicoDucky!\n")
        while not button.value:  # wait for release
            pass
    time.sleep(0.05)
