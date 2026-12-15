// PicoDucky demo firmware (pico-sdk + TinyUSB), runs on real hardware and in
// the emulator:
//   * LED1 (GP12/13/14) fades through a rainbow with PWM
//   * LED0 (GP19/20/21) is green, turns blue while the button is held and red
//     while typing
//   * pressing the button (GP11) types "Hello from PicoDucky!" as a USB
//     keyboard and logs to the USB serial port
// Both LEDs are common-anode: a channel lights when its pin is LOW.
#include <stdio.h>
#include <string.h>
#include "pico/stdlib.h"
#include "hardware/pwm.h"
#include "tusb.h"

#define BUTTON_PIN 11
static const uint LED1[3] = {12, 13, 14};
static const uint LED0[3] = {19, 20, 21};

static void led_init(const uint pins[3]) {
    for (int i = 0; i < 3; i++) {
        gpio_set_function(pins[i], GPIO_FUNC_PWM);
        uint slice = pwm_gpio_to_slice_num(pins[i]);
        pwm_config c = pwm_get_default_config();
        pwm_config_set_wrap(&c, 255);
        pwm_init(slice, &c, true);
        pwm_set_gpio_level(pins[i], 256); // off (active-low: always high)
    }
}

static void led_set(const uint pins[3], uint8_t r, uint8_t g, uint8_t b) {
    const uint8_t v[3] = {r, g, b};
    for (int i = 0; i < 3; i++) pwm_set_gpio_level(pins[i], 256 - v[i]); // invert for common anode
}

static void wheel(uint8_t pos, uint8_t *r, uint8_t *g, uint8_t *b) {
    if (pos < 85) { *r = 255 - pos * 3; *g = pos * 3; *b = 0; }
    else if (pos < 170) { pos -= 85; *r = 0; *g = 255 - pos * 3; *b = pos * 3; }
    else { pos -= 170; *r = pos * 3; *g = 0; *b = 255 - pos * 3; }
}

static void log_cdc(const char *s) {
    if (tud_cdc_connected()) {
        tud_cdc_write_str(s);
        tud_cdc_write_flush();
    }
}

// Typing state machine: one key press + release per HID report slot.
static const char *typing = NULL;
static bool key_down = false;

static void hid_task(void) {
    if (!typing || !tud_hid_ready()) return;
    if (key_down) {
        tud_hid_keyboard_report(0, 0, NULL);
        key_down = false;
        typing++;
        if (!*typing) {
            typing = NULL;
            log_cdc("done typing\r\n");
        }
        return;
    }
    static const uint8_t conv[128][2] = { HID_ASCII_TO_KEYCODE };
    uint8_t ch = (uint8_t)*typing;
    uint8_t keycode[6] = {conv[ch][1], 0, 0, 0, 0, 0};
    uint8_t mod = conv[ch][0] ? KEYBOARD_MODIFIER_LEFTSHIFT : 0;
    tud_hid_keyboard_report(0, mod, keycode);
    key_down = true;
}

int main(void) {
    gpio_init(BUTTON_PIN);
    gpio_set_dir(BUTTON_PIN, GPIO_IN);
    gpio_pull_up(BUTTON_PIN);
    led_init(LED1);
    led_init(LED0);
    tusb_init();

    uint8_t hue = 0;
    bool was_pressed = false;
    absolute_time_t next_fade = get_absolute_time();
    while (true) {
        tud_task();
        hid_task();
        if (time_reached(next_fade)) {
            next_fade = make_timeout_time_ms(20);
            uint8_t r, g, b;
            wheel(hue++, &r, &g, &b);
            led_set(LED1, r, g, b);
        }
        bool pressed = !gpio_get(BUTTON_PIN);
        if (typing) led_set(LED0, 255, 0, 0);
        else if (pressed) led_set(LED0, 0, 0, 255);
        else led_set(LED0, 0, 160, 0);
        if (pressed && !was_pressed) {
            log_cdc("button pressed\r\n");
            if (!typing && tud_hid_ready()) typing = "Hello from PicoDucky!";
        }
        was_pressed = pressed;
    }
}

// Required TinyUSB HID callbacks.
uint16_t tud_hid_get_report_cb(uint8_t instance, uint8_t report_id, hid_report_type_t report_type, uint8_t *buffer,
                               uint16_t reqlen) {
    (void)instance; (void)report_id; (void)report_type; (void)buffer; (void)reqlen;
    return 0;
}
void tud_hid_set_report_cb(uint8_t instance, uint8_t report_id, hid_report_type_t report_type, uint8_t const *buffer,
                           uint16_t bufsize) {
    (void)instance; (void)report_id; (void)report_type; (void)buffer; (void)bufsize;
}
