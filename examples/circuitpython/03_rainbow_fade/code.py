# Smooth rainbow on both LEDs using PWM. LED0 runs half a wheel behind LED1.
# Hold the button to speed it up.
import time
import board
import digitalio
from rainbowio import colorwheel
from adafruit_rgbled import RGBLED

led1 = RGBLED(board.GP12, board.GP13, board.GP14, invert_pwm=True)
led0 = RGBLED(board.GP19, board.GP20, board.GP21, invert_pwm=True)
button = digitalio.DigitalInOut(board.GP11)
button.switch_to_input(pull=digitalio.Pull.UP)

hue = 0
while True:
    led1.color = colorwheel(hue)
    led0.color = colorwheel(hue + 128)
    hue = (hue + (6 if not button.value else 1)) % 256
    time.sleep(0.02)
