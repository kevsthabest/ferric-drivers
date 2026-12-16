/* SPDX-License-Identifier: GPL-2.0-only */
#include "guest_bus.h"

static int response_line(const struct mpu401_bus *bus)
{
    return !bus->core.uart && bus->core.count != 0;
}

static void update_line(struct mpu401_bus *bus, int old)
{
    if (!response_line(bus))
        bus->irq_pending = 0;
    else if (!old)
        bus->irq_pending = 1;
}

void mpu401_bus_init(struct mpu401_bus *bus, uint16_t base,
                     mpu401_sink sink, void *context)
{
    mpu401_init(&bus->core,sink,context);
    bus->port = base;
    bus->irq_pending = bus->eoi_remaining = 0;
}

int mpu401_bus_read(struct mpu401_bus *bus, uint16_t port, uint8_t *value)
{
    if (port == bus->port) {
        int old = response_line(bus);
        *value = mpu401_read(&bus->core);
        update_line(bus,old);
    } else if ((unsigned long)port == (unsigned long)bus->port + 1) {
        *value = mpu401_status(&bus->core);
    } else return 0;
    return 1;
}

int mpu401_bus_write(struct mpu401_bus *bus, uint16_t port, uint8_t value)
{
    int old = response_line(bus);
    if (port == bus->port) {
        (void)mpu401_data(&bus->core,value);
    } else if ((unsigned long)port == (unsigned long)bus->port + 1) {
        if (value == 0xff) {
            /* Reset replaces the FIFO. Even if a previous edge hasn't
             * been serviced, only the reset reply remains. Don't wipe
             * a guest PIC transaction already waiting for its EOIs. */
            old = 0;
            bus->irq_pending = 0;
        }
        (void)mpu401_command(&bus->core,value);
    } else return 0;
    update_line(bus,old);
    return 1;
}

unsigned mpu401_bus_advance_us(struct mpu401_bus *bus, uint32_t elapsed_us)
{
    int old = response_line(bus);
    unsigned ticks = mpu401_advance_us(&bus->core,elapsed_us);
    update_line(bus,old);
    return ticks;
}

int mpu401_bus_take_irq(struct mpu401_bus *bus, uint8_t master_imr,
                       uint8_t slave_imr, int guest_interruptible)
{
    if (!guest_interruptible || !bus->irq_pending || bus->eoi_remaining ||
        (master_imr & 0x04) || (slave_imr & 0x02))
        return 0;
    bus->irq_pending = 0;
    bus->eoi_remaining = MPU401_EOI_MASTER | MPU401_EOI_SLAVE;
    return 1;
}

int mpu401_bus_eoi(struct mpu401_bus *bus, unsigned pic)
{
    if ((pic != MPU401_EOI_MASTER && pic != MPU401_EOI_SLAVE) ||
        !(bus->eoi_remaining & pic))
        return 0;
    bus->eoi_remaining &= (uint8_t)~pic;
    return 1;
}
