#include "gf1.h"
#include <assert.h>
#include <stdio.h>

static uint8_t ram[GF1_RAM_BYTES + 2];

static void put(struct gf1 *dev, unsigned port, unsigned width, uint16_t value)
{
    assert(gf1_write(dev, port, width, value));
}

static uint16_t get(struct gf1 *dev, unsigned port, unsigned width)
{
    uint16_t value;
    assert(gf1_read(dev, port, width, &value));
    return value;
}

static void address(struct gf1 *dev, uint32_t value, int byte_io)
{
    put(dev, GF1_REGISTER_SELECT, 1, GF1_DRAM_LOW);
    if (byte_io) {
        put(dev, GF1_DATA_LOW, 1, (uint8_t)value);
        put(dev, GF1_DATA_HIGH, 1, (uint8_t)(value >> 8));
    } else {
        put(dev, GF1_DATA_LOW, 2, (uint16_t)value);
    }
    put(dev, GF1_REGISTER_SELECT, 1, GF1_DRAM_HIGH);
    put(dev, GF1_DATA_HIGH, 1, (uint8_t)(value >> 16));
}

int main(void)
{
    struct gf1 dev;
    uint16_t unchanged = 0x1234;
    static const uint32_t locations[] = {0, 1, 0x1234, 0x10000, 0x41234, 0xfffff};
    unsigned i;

    ram[0] = 0xa5;
    ram[GF1_RAM_BYTES + 1] = 0x5a;
    assert(!gf1_init(&dev, ram, GF1_RAM_BYTES - 1));
    assert(gf1_init(&dev, ram + 1, GF1_RAM_BYTES));

    put(&dev, GF1_REGISTER_SELECT, 1, GF1_RESET);
    assert(get(&dev, GF1_DATA_HIGH, 1) == 0);
    put(&dev, GF1_DATA_HIGH, 1, 7);
    assert(get(&dev, GF1_DATA_LOW, 2) == 0x100);
    put(&dev, GF1_DATA_LOW, 2, 0x700);
    assert(get(&dev, GF1_DATA_HIGH, 1) == 7);

    for (i = 0; i < sizeof(locations) / sizeof(locations[0]); ++i) {
        address(&dev, locations[i], 0);
        assert(get(&dev, GF1_DRAM_DATA, 1) == 0);
        put(&dev, GF1_DRAM_DATA, 1, (uint16_t)(0x51 + i));
        assert(get(&dev, GF1_DRAM_DATA, 1) == 0x51 + i); /* No auto-increment. */
    }
    for (i = 0; i < sizeof(locations) / sizeof(locations[0]); ++i) {
        address(&dev, locations[i], 1);
        assert(get(&dev, GF1_DRAM_DATA, 1) == 0x51 + i);
    }
    address(&dev, 0xffffff, 1);
    assert(get(&dev, GF1_DRAM_DATA, 1) == 0x56); /* 20-bit address bus. */
    assert(!gf1_write(&dev, 0x330, 1, 0));
    assert(!gf1_write(&dev, GF1_DRAM_DATA, 2, 0));
    assert(!gf1_read(&dev, 0x106, 1, &unchanged) && unchanged == 0x1234);
    assert(get(&dev, GF1_DRAM_DATA, 1) == 0x56);

    put(&dev, GF1_REGISTER_SELECT, 1, GF1_RESET);
    put(&dev, GF1_DATA_HIGH, 1, 6);
    assert(get(&dev, GF1_DATA_HIGH, 1) == 0);
    assert(get(&dev, GF1_DRAM_DATA, 1) == 0x51); /* Reset preserves RAM. */
    assert(ram[0] == 0xa5 && ram[GF1_RAM_BYTES + 1] == 0x5a);
    puts("GF1 probe: reset, split/word I/O, and 1 MiB DRAM readback PASS");
    return 0;
}
