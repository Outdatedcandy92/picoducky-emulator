# boot.py runs once after a hard reset (press Reset to re-run it).
# Unless the button is held while plugging in, hide the CIRCUITPY drive
# and give the device a different USB name.
import board
import digitalio
import storage
import supervisor

button = digitalio.DigitalInOut(board.GP11)
button.switch_to_input(pull=digitalio.Pull.UP)

if button.value:  # not pressed
    storage.disable_usb_drive()
    supervisor.set_usb_identification("Generic", "USB Keyboard")
    print("Stealth mode: drive hidden")
else:
    print("Button held: CIRCUITPY drive visible")
button.deinit()
