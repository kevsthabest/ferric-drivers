#include "gf1.h"
#include <string.h>

int gf1_init(struct gf1 *dev, uint8_t *ram, size_t bytes)
{
    if (!dev || !ram || bytes != GF1_RAM_BYTES)
        return 0;
    memset(dev, 0, sizeof(*dev));
    memset(ram, 0, bytes);
    dev->ram = ram;
    return 1;
}

static void write_register(struct gf1 *dev)
{
    uint8_t high = (uint8_t)(dev->data >> 8);
    switch (dev->selected) {
    case GF1_DRAM_LOW:
        dev->address = (dev->address & UINT32_C(0xff0000)) | dev->data;
        break;
    case GF1_DRAM_HIGH:
        dev->address = (dev->address & UINT32_C(0xffff)) | ((uint32_t)high << 16);
        break;
    case GF1_RESET:
        if (!(high & 1)) {
            dev->address = 0;
            dev->voice = 0;
            dev->reset = 0;
        } else {
            /* A write that releases reset does not also enable DAC/IRQ. */
            dev->reset = high & (dev->reset & 1 ? 7 : 1);
        }
        break;
    }
}

int gf1_write(struct gf1 *dev, unsigned offset, unsigned width, uint16_t value)
{
    if (!dev || !dev->ram || (width != 1 && !(width == 2 && offset == GF1_DATA_LOW)))
        return 0;
    switch (offset) {
    case GF1_VOICE_SELECT:
        dev->voice = (uint8_t)(value & 31);
        break;
    case GF1_REGISTER_SELECT:
        dev->selected = (uint8_t)value;
        dev->data = 0;
        break;
    case GF1_DATA_LOW:
        dev->data = width == 2 ? value : (uint8_t)value;
        if (width == 2)
            write_register(dev);
        break;
    case GF1_DATA_HIGH:
        dev->data = (dev->data & 0xffu) | ((uint16_t)(uint8_t)value << 8);
        write_register(dev);
        break;
    case GF1_DRAM_DATA:
        dev->ram[dev->address & (GF1_RAM_BYTES - 1)] = (uint8_t)value;
        return 1;
    default:
        return 0;
    }
    dev->latch = (uint8_t)value;
    return 1;
}

int gf1_read(struct gf1 *dev, unsigned offset, unsigned width, uint16_t *value)
{
    uint16_t result;
    if (!dev || !dev->ram || !value ||
        (width != 1 && !(width == 2 && offset == GF1_DATA_LOW)))
        return 0;
    switch (offset) {
    case GF1_VOICE_SELECT:
    case GF1_REGISTER_SELECT:
        result = dev->latch;
        break;
    case GF1_DATA_LOW:
    case GF1_DATA_HIGH:
        /* Only reset readback is modeled. A claimed but unsupported register
         * returns all ones; callers must not forward it to physical hardware. */
        result = dev->selected == GF1_RESET ? (uint16_t)(dev->reset << 8) : 0xffffu;
        if (offset == GF1_DATA_HIGH)
            result >>= 8;
        else if (width == 1)
            result &= 0xffu;
        dev->latch = (uint8_t)result;
        break;
    case GF1_DRAM_DATA:
        result = dev->ram[dev->address & (GF1_RAM_BYTES - 1)];
        break;
    default:
        return 0;
    }
    *value = result;
    return 1;
}
