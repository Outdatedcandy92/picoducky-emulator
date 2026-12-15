# Check the USB tab to see what boot.py configured.
# Hold the button (right-click it to latch), then press Reset to boot with the drive visible.
import time
import board
import usb_hid
from adafruit_hid.keyboard import Keyboard
from adafruit_hid.keyboard_layout_us import KeyboardLayoutUS
from adafruit_rgbled import RGBLED

led0 = RGBLED(board.GP19, board.GP20, board.GP21, invert_pwm=True)
kbd = Keyboard(usb_hid.devices)
layout = KeyboardLayoutUS(kbd)

led0.color = (0, 0, 255)
time.sleep(2)
layout.write("echo hi")  # goes wherever the PC's focus is (nowhere, on an empty desktop)
led0.color = (0, 0, 0)
print("done")
