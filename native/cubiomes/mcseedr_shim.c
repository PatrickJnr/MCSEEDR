#include "mcseedr_shim.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "biomes.h"
#include "finders.h"
#include "generator.h"
#include "terrainnoise.h"
#include "util.h"

#define SEA_LEVEL 63
#define LOW_CELL 15
#define HIGH_CELL 48
#define LOWEST (LOW_CELL * 8 - 64)

struct McseedrGen {
    Generator g;
    TerrainNoise *terrain;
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
    if (gen) {
        free(gen->terrain);
    }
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

static const TerrainNoise *terrain_of(McseedrGen *gen) {
    TerrainNoise *terrain = gen->terrain;
    if (terrain && terrain->g.seed == gen->g.seed && terrain->g.dim == gen->g.dim) {
        return terrain;
    }
    if (!terrain) {
        terrain = (TerrainNoise *)calloc(1, sizeof(TerrainNoise));
        if (!terrain) {
            return NULL;
        }
        setupTerrainNoise(terrain, gen->g.mc, gen->g.flags);
        gen->terrain = terrain;
    }
    initTerrainNoise(terrain, gen->g.seed, gen->g.dim);
    return terrain;
}

static void density_column(const TerrainNoise *terrain, int cell_x, int cell_z, double column[]) {
    int x = cell_x * 4, z = cell_z * 4;
    int cell;
    float climate[4];
    sampleNoiseParameters(&terrain->g.bn, cell_x, cell_z, climate);
    double depth = getSpline(terrain->g.bn.sp, climate) - 0.50375f;
    double factor = getSpline(terrain->factorSpline, climate);
    double jagged = sampleDoublePerlin(&terrain->noises[OTP_JAGGED], x * 1500.0, 0, z * 1500.0);
    jagged *= (jagged < 0.0 ? 0.5 : 1.0) * getSpline(terrain->jaggednessSpline, climate);
    for (cell = LOW_CELL; cell <= HIGH_CELL; cell++) {
        int y = cell * 8 - 64;
        double rough = sampleSpaghettiRoughness(terrain, x, y, z);
        double entrances = sampleEntrances(terrain, x, y, z, rough);
        double density = sampleSlopedCheese(terrain, x, y, z, depth, factor, jagged);
        density = density < 1.5625
            ? fmin(density, 5.0 * entrances)
            : sampleUnderground(terrain, x, y, z, rough, entrances, density);
        column[cell - LOW_CELL] = lerp(clampedMap(y, 240, 256, 1.0, 0.0), -0.078125, density);
    }
}

static int noodle_cave(const TerrainNoise *terrain, int x, int y, int z) {
    double toggle = 0.0, width = 0.0, ridge_a = 0.0, ridge_b = 0.0;
    double u = (x & 3) / 4.0, v = (y & 7) / 8.0, w = (z & 3) / 4.0;
    int i;
    for (i = 0; i < 8; i++) {
        double part = (i & 1 ? u : 1.0 - u) * (i & 2 ? v : 1.0 - v) * (i & 4 ? w : 1.0 - w);
        if (part > 0.0) {
            int cx = (x & ~3) + (i & 1 ? 4 : 0), cy = (y & ~7) + (i & 2 ? 8 : 0), cz = (z & ~3) + (i & 4 ? 4 : 0);
            double ax = cx * 8.0 / 3.0, ay = cy * 8.0 / 3.0, az = cz * 8.0 / 3.0;
            toggle += part * sampleDoublePerlin(&terrain->noises[OTP_NOODLE], cx, cy, cz);
            width += part * (0.075 + 0.025 * sampleDoublePerlin(&terrain->noises[OTP_NOODLE_THICKNESS], cx, cy, cz));
            ridge_a += part * sampleDoublePerlin(&terrain->noises[OTP_NOODLE_RIDGE_A], ax, ay, az);
            ridge_b += part * sampleDoublePerlin(&terrain->noises[OTP_NOODLE_RIDGE_B], ax, ay, az);
        }
    }
    return toggle >= 0.0 && 1.5 * fmax(fabs(ridge_a), fabs(ridge_b)) <= width;
}

static int above_sea(const TerrainNoise *terrain, int x, int z) {
    double columns[4][HIGH_CELL - LOW_CELL + 1];
    uint8_t solid[(HIGH_CELL - LOW_CELL) * 8];
    int i;
    for (i = 0; i < 4; i++) {
        density_column(terrain, (x >> 2) + (i >> 1), (z >> 2) + (i & 1), columns[i]);
    }
    generateColumn(solid, columns[0], columns[1], columns[2], columns[3], LOW_CELL, HIGH_CELL, 8,
        (x & 3) / 4.0, (z & 3) / 4.0, INTERP_1_18, -64, 0);
    for (i = (HIGH_CELL - LOW_CELL) * 8 - 1; i >= SEA_LEVEL - LOWEST; i--) {
        if (solid[i] && !noodle_cave(terrain, x, i + LOWEST, z)) {
            return 1;
        }
    }
    return 0;
}

static int temple_stands(McseedrGen *gen, int x, int z, int width, int depth) {
    const TerrainNoise *terrain = terrain_of(gen);
    return !terrain || (above_sea(terrain, x, z) && above_sea(terrain, x + width, z)
        && above_sea(terrain, x, z + depth) && above_sea(terrain, x + width, z + depth));
}

int mcseedr_structure_viable(McseedrGen *gen, int stype, int block_x, int block_z, uint32_t flags) {
    if (!gen || !isViableStructurePos(stype, &gen->g, block_x, block_z, flags)) {
        return 0;
    }
    if (stype == End_City) {
        const TerrainNoise *terrain = terrain_of(gen);
        return !terrain || isViableEndCityTerrain(&gen->g, &terrain->sn, block_x, block_z) != 0;
    }
    if (gen->g.mc >= MC_1_18 && stype == Desert_Pyramid) {
        return temple_stands(gen, block_x, block_z, 21, 21);
    }
    if (gen->g.mc >= MC_1_18 && stype == Jungle_Temple) {
        return temple_stands(gen, block_x, block_z, 12, 15);
    }
    return 1;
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
