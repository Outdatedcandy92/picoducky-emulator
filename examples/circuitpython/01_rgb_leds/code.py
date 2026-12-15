# PicoDucky RGB LED demo (from the PicoDucky docs).
# Both LEDs are common-anode, so invert_pwm=True makes 255 mean "full on".
import time
import board
from adafruit_rgbled import RGBLED

led1 = RGBLED(board.GP12, board.GP13, board.GP14, invert_pwm=True)
led0 = RGBLED(board.GP19, board.GP20, board.GP21, invert_pwm=True)

while True:
    led1.color = (255, 0, 0)      # red
    time.sleep(0.5)
    led1.color = (0, 0, 255)      # blue
    time.sleep(0.5)
    led0.color = (0, 255, 0)      # green
    time.sleep(0.5)
    led0.color = (255, 255, 0)    # yellow
    time.sleep(0.5)
