#include "mcseedr_shim.h"

#include <stdlib.h>
#include <string.h>

#include "biomes.h"
#include "finders.h"
#include "generator.h"
#include "util.h"

struct McseedrGen {
    Generator g;
};

struct McseedrStrongholds {
    StrongholdIter sh;
};

int mcseedr_mc_from_name(const char *name) {
    if (!name) {
        return MC_UNDEF;
    }
    return str2mc(name);
}

const char *mcseedr_mc_name(int mc) {
    return mc2str(mc);
}

McseedrGen *mcseedr_gen_create(int mc, uint32_t flags, int dim, uint64_t seed) {
    if (mc == MC_UNDEF) {
        return NULL;
    }
    McseedrGen *handle = (McseedrGen *)calloc(1, sizeof(McseedrGen));
    if (!handle) {
        return NULL;
    }
    setupGenerator(&handle->g, mc, flags);
    applySeed(&handle->g, dim, seed);
    return handle;
}

int mcseedr_gen_apply_seed(McseedrGen *gen, int dim, uint64_t seed) {
    if (!gen) {
        return 0;
    }
    applySeed(&gen->g, dim, seed);
    return 1;
}

void mcseedr_gen_destroy(McseedrGen *gen) {
    free(gen);
}

int mcseedr_gen_biome_at(const McseedrGen *gen, int scale, int x, int y, int z) {
    if (!gen) {
        return -1;
    }
    return getBiomeAt(&gen->g, scale, x, y, z);
}

int mcseedr_gen_biomes(const McseedrGen *gen, int scale, int x, int y, int z, int sx, int sy, int sz, int *out, size_t out_len) {
    if (!gen || !out || sx <= 0 || sy <= 0 || sz <= 0) {
        return -1;
    }
    size_t ux = (size_t)sx;
    size_t uy = (size_t)sy;
    size_t uz = (size_t)sz;
    if (ux > SIZE_MAX / uy || ux * uy > SIZE_MAX / uz) {
        return -1;
    }
    size_t expected = ux * uy * uz;
    if (out_len < expected) {
        return -2;
    }
    Range r;
    r.scale = scale;
    r.x = x;
    r.z = z;
    r.sx = sx;
    r.sz = sz;
    r.y = y;
    r.sy = sy;
    int *cache = allocCache(&gen->g, r);
    if (!cache) {
        return -3;
    }
    int err = genBiomes(&gen->g, cache, r);
    if (!err) {
        memcpy(out, cache, expected * sizeof(int));
    }
    free(cache);
    return err;
}

int mcseedr_gen_approx_height(McseedrGen *gen, int x, int z, int w, int h, float *y) {
    if (!gen || !y || w <= 0 || h <= 0) {
        return -1;
    }
    SurfaceNoise sn;
    initSurfaceNoise(&sn, gen->g.dim, gen->g.seed, gen->g.mc);
    return mapApproxHeight(y, NULL, &gen->g, &sn, x, z, w, h);
}

int mcseedr_structure_config(int stype, int mc, int *region_size, int *chunk_range, int *dim, int *salt) {
    StructureConfig conf;
    memset(&conf, 0, sizeof(conf));
    if (!getStructureConfig(stype, mc, &conf)) {
        return 0;
    }
    if (region_size) {
        *region_size = conf.regionSize;
    }
    if (chunk_range) {
        *chunk_range = conf.chunkRange;
    }
    if (dim) {
        *dim = conf.dim;
    }
    if (salt) {
        *salt = conf.salt;
    }
    return 1;
}

int mcseedr_structure_pos(int stype, int mc, uint64_t seed, int reg_x, int reg_z, int *x, int *z) {
    Pos pos;
    pos.x = 0;
    pos.z = 0;
    if (!getStructurePos(stype, mc, seed, reg_x, reg_z, &pos)) {
        return 0;
    }
    if (x) {
        *x = pos.x;
    }
    if (z) {
        *z = pos.z;
    }
    return 1;
}

int mcseedr_structure_viable(McseedrGen *gen, int stype, int block_x, int block_z, uint32_t flags) {
    if (!gen) {
        return 0;
    }
    return isViableStructurePos(stype, &gen->g, block_x, block_z, flags) != 0;
}

int mcseedr_estimate_spawn(McseedrGen *gen, int *x, int *z) {
    if (!gen) {
        return 0;
    }
    uint64_t rng = 0;
    Pos pos = estimateSpawn(&gen->g, &rng);
    if (x) {
        *x = pos.x;
    }
    if (z) {
        *z = pos.z;
    }
    return 1;
}

int mcseedr_spawn(McseedrGen *gen, int *x, int *z) {
    if (!gen) {
        return 0;
    }
    Pos pos = getSpawn(&gen->g);
    if (x) {
        *x = pos.x;
    }
    if (z) {
        *z = pos.z;
    }
    return 1;
}

int mcseedr_is_slime_chunk(uint64_t seed, int chunk_x, int chunk_z) {
    return isSlimeChunk(seed, chunk_x, chunk_z) != 0;
}

const char *mcseedr_biome_name(int mc, int id) {
    return biome2str(mc, id);
}

const char *mcseedr_structure_name(int stype) {
    return struct2str(stype);
}

int mcseedr_biome_color(int id, unsigned char *r, unsigned char *g, unsigned char *b) {
    if (!r || !g || !b || id < 0 || id > 255) {
        return 0;
    }
    static unsigned char colors[256][3];
    static int ready = 0;
    if (!ready) {
        initBiomeColors(colors);
        ready = 1;
    }
    *r = colors[id][0];
    *g = colors[id][1];
    *b = colors[id][2];
    return 1;
}

McseedrStrongholds *mcseedr_strongholds_create(int mc, uint64_t seed, int *x, int *z) {
    McseedrStrongholds *handle = (McseedrStrongholds *)calloc(1, sizeof(McseedrStrongholds));
    if (!handle) {
        return NULL;
    }
    Pos first = initFirstStronghold(&handle->sh, mc, seed);
    if (x) {
        *x = first.x;
    }
    if (z) {
        *z = first.z;
    }
    return handle;
}

int mcseedr_strongholds_next(McseedrStrongholds *handle, const McseedrGen *gen, int *x, int *z) {
    if (!handle || !gen) {
        return 0;
    }
    if (nextStronghold(&handle->sh, &gen->g) <= 0) {
        return 0;
    }
    if (x) {
        *x = handle->sh.pos.x;
    }
    if (z) {
        *z = handle->sh.pos.z;
    }
    return 1;
}

void mcseedr_strongholds_destroy(McseedrStrongholds *handle) {
    free(handle);
}
