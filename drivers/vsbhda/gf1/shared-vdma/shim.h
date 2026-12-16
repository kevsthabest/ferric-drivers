/* Host shim solely for the exact-source coexistence gate. */
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>
#define SB16 1
#define DMA_REG_STATUS_CMD 8
#define DMA_REG_STATUS_CMD16 0xd0
#define DMA_REG_SINGLEMASK 0x0a
#define DMA_REG_MODE 0x0b
#define DMA_REG_FLIPFLOP 0x0c
#define DMA_REG_IMM_RESET 0x0d
#define DMA_REG_MASK_RESET 0x0e
#define DMA_REG_MULTIMASK 0x0f
#define DMA_REG_MODE_AUTO 0x10
#define TRAPF_OUT 1
#define dbgprintf(args) ((void)0)
#define min(a,b) ((a)<(b)?(a):(b))
typedef uint8_t (*PORT_TRAP_HANDLER)(uint16_t,uint8_t,uint16_t);
typedef struct {uint32_t address,size;} __dpmi_meminfo;
void __dpmi_physical_address_mapping(__dpmi_meminfo *);
void __dpmi_free_physical_address_mapping(__dpmi_meminfo *);
void *NearPtr(uint32_t);
int VSB_GetDMA(void);
int VSB_Running(void);
int VDMA_IsAuto(int);
void VDMA_WriteData(int,uint8_t,uint8_t);
uint8_t UntrappedIO_IN(uint16_t);
void UntrappedIO_OUT(uint16_t,uint8_t);
void PTRAP_AddRange(uint16_t,unsigned,const PORT_TRAP_HANDLER *);
