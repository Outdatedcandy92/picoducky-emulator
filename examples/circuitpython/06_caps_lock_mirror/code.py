# Mirror the computer's Caps Lock light on LED1 (reads the HID LED output report).
# Toggle Caps Lock on your keyboard (the LED follows the PC's Caps Lock state), or press the button
# to make the PicoDucky press Caps Lock itself.
import time
import board
import digitalio
import usb_hid
from adafruit_hid.keyboard import Keyboard
from adafruit_hid.keycode import Keycode
from adafruit_rgbled import RGBLED

kbd = Keyboard(usb_hid.devices)
led1 = RGBLED(board.GP12, board.GP13, board.GP14, invert_pwm=True)
button = digitalio.DigitalInOut(board.GP11)
button.switch_to_input(pull=digitalio.Pull.UP)

was_pressed = False
last = None
while True:
    caps = kbd.led_on(Keyboard.LED_CAPS_LOCK)
    if caps != last:
        print("Caps Lock is", "ON" if caps else "off")
        led1.color = (255, 80, 0) if caps else (0, 0, 40)
        last = caps
    pressed = not button.value
    if pressed and not was_pressed:
        kbd.send(Keycode.CAPS_LOCK)
    was_pressed = pressed
    time.sleep(0.02)
