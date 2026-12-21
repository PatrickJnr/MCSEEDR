#ifndef MCSEEDR_SHIM_H
#define MCSEEDR_SHIM_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct McseedrGen McseedrGen;
typedef struct McseedrStrongholds McseedrStrongholds;

int mcseedr_mc_from_name(const char *name);
const char *mcseedr_mc_name(int mc);

McseedrGen *mcseedr_gen_create(int mc, uint32_t flags, int dim, uint64_t seed);
int mcseedr_gen_apply_seed(McseedrGen *gen, int dim, uint64_t seed);
void mcseedr_gen_destroy(McseedrGen *gen);
int mcseedr_gen_biome_at(const McseedrGen *gen, int scale, int x, int y, int z);
int mcseedr_gen_biomes(const McseedrGen *gen, int scale, int x, int y, int z, int sx, int sy, int sz, int *out, size_t out_len);
int mcseedr_gen_approx_height(McseedrGen *gen, int x, int z, int w, int h, float *y);

int mcseedr_structure_config(int stype, int mc, int *region_size, int *chunk_range, int *dim, int *salt);
int mcseedr_structure_pos(int stype, int mc, uint64_t seed, int reg_x, int reg_z, int *x, int *z);
int mcseedr_structure_viable(McseedrGen *gen, int stype, int block_x, int block_z, uint32_t flags);

int mcseedr_estimate_spawn(McseedrGen *gen, int *x, int *z);
int mcseedr_spawn(McseedrGen *gen, int *x, int *z);
int mcseedr_is_slime_chunk(uint64_t seed, int chunk_x, int chunk_z);

const char *mcseedr_biome_name(int mc, int id);
const char *mcseedr_structure_name(int stype);
int mcseedr_biome_color(int id, unsigned char *r, unsigned char *g, unsigned char *b);

McseedrStrongholds *mcseedr_strongholds_create(int mc, uint64_t seed, int *x, int *z);
int mcseedr_strongholds_next(McseedrStrongholds *handle, const McseedrGen *gen, int *x, int *z);
void mcseedr_strongholds_destroy(McseedrStrongholds *handle);

#ifdef __cplusplus
}
#endif

#endif
