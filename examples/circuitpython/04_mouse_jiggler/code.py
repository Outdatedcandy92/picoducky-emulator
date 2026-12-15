# Mouse jiggler: press the button to toggle. LED0 is green while jiggling.
import time
import board
import keypad
import usb_hid
from adafruit_hid.mouse import Mouse
from adafruit_rgbled import RGBLED

mouse = Mouse(usb_hid.devices)
keys = keypad.Keys((board.GP11,), value_when_pressed=False, pull=True)
led0 = RGBLED(board.GP19, board.GP20, board.GP21, invert_pwm=True)

active = False
last_move = 0
step = 0
moves = ((60, 0), (0, 60), (-60, 0), (0, -60))

while True:
    event = keys.events.get()
    if event and event.pressed:
        active = not active
        print("Jiggler", "ON" if active else "off")
        led0.color = (0, 255, 0) if active else (0, 0, 0)
    if active and time.monotonic() - last_move > 0.5:
        dx, dy = moves[step % 4]
        for _ in range(10):  # glide instead of jump
            mouse.move(x=dx // 10, y=dy // 10)
        step += 1
        last_move = time.monotonic()
    time.sleep(0.01)
