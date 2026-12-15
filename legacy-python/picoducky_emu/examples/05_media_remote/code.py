# One-button media remote using adafruit_debouncer.Button:
#   single press -> play/pause, double press -> next track, long press -> mute
import time
import board
import digitalio
import usb_hid
from adafruit_debouncer import Button
from adafruit_hid.consumer_control import ConsumerControl
from adafruit_hid.consumer_control_code import ConsumerControlCode
from adafruit_rgbled import RGBLED

pin = digitalio.DigitalInOut(board.GP11)
pin.switch_to_input(pull=digitalio.Pull.UP)
button = Button(pin, short_duration_ms=300, long_duration_ms=700)
cc = ConsumerControl(usb_hid.devices)
led1 = RGBLED(board.GP12, board.GP13, board.GP14, invert_pwm=True)


def flash(color):
    led1.color = color
    time.sleep(0.12)
    led1.color = (0, 0, 0)


print("single = play/pause, double = next track, long = mute")
while True:
    button.update()
    if button.long_press:
        cc.send(ConsumerControlCode.MUTE)
        print("mute")
        flash((255, 0, 0))
    count = button.short_count
    if count == 1:
        cc.send(ConsumerControlCode.PLAY_PAUSE)
        print("play/pause")
        flash((0, 255, 0))
    elif count >= 2:
        cc.send(ConsumerControlCode.SCAN_NEXT_TRACK)
        print("next track")
        flash((0, 0, 255))
