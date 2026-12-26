package tables;

import java.io.InputStream;
import java.io.OutputStream;
import java.io.PrintStream;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.Executor;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Stream;

public class BlockTables {
    static final String WORLD = "net.minecraft.world.level.";
    static final String BLOCK = WORLD + "block.Block";
    static final String STATE = WORLD + "block.state.BlockBehaviour$BlockStateBase";
    static final String FLUID = WORLD + "material.FluidState";
    static final String SHAPE = "net.minecraft.world.phys.shapes.VoxelShape";
    static final String ENTITY = WORLD + "block.entity.BlockEntity";
    static final String TAG = "net.minecraft.nbt.CompoundTag";

    record Member(String name, String hidden, List<String> parameters) {}

    static final Map<String, String> hidden = new HashMap<>();
    static final Map<String, String> known = new HashMap<>();
    static final Map<String, List<Member>> members = new HashMap<>();
    static final Map<String, List<Method>> found = new HashMap<>();
    static final Map<String, Class<?>> simple =
            Map.of("int", int.class, "boolean", boolean.class, "float", float.class, "double", double.class);

    static final Map<String, String> renamed = Map.ofEntries(
            Map.entry("AbstractGlassBlock", "TransparentBlock"),
            Map.entry("BambooBlock", "BambooStalkBlock"),
            Map.entry("BushBlock", "VegetationBlock"),
            Map.entry("DeadBushBlock", "DryVegetationBlock"),
            Map.entry("DirtPathBlock", "PathBlock"),
            Map.entry("EnchantmentTableBlock", "EnchantingTableBlock"),
            Map.entry("FarmBlock", "FarmlandBlock"),
            Map.entry("FungusBlock", "NetherFungusBlock"),
            Map.entry("MossBlock", "BonemealableFeaturePlacerBlock"),
            Map.entry("OreBlock", "DropExperienceBlock"),
            Map.entry("PinkPetalsBlock", "FlowerBedBlock"),
            Map.entry("RedStoneWireBlock", "RedstoneWireBlock"),
            Map.entry("RootsBlock", "NetherRootsBlock"),
            Map.entry("SnowyDirtBlock", "SnowyBlock"),
            Map.entry("SpreadingSnowyDirtBlock", "SpreadingSnowyBlock"),
            Map.entry("SuspiciousSandBlock", "BrushableBlock"),
            Map.entry("TorchBlock", "BaseTorchBlock"),
            Map.entry("WaterlilyBlock", "LilyPadBlock"));

    static void readNames(Path path) throws Exception {
        String owner = null;
        Pattern method = Pattern.compile("^\\s+(?:\\d+:\\d+:)?\\S+ ([\\w$<>]+)\\(([^)]*)\\)(?::\\d+:\\d+)? -> (\\S+)$");
        Pattern field = Pattern.compile("^\\s+\\S+ ([\\w$]+) -> (\\S+)$");
        for (String line : Files.readAllLines(path)) {
            if (line.startsWith("#")) continue;
            if (!line.startsWith(" ")) {
                String[] sides = line.substring(0, line.length() - 1).split(" -> ");
                owner = sides[0];
                hidden.put(sides[0], sides[1]);
                known.put(sides[1], sides[0]);
                continue;
            }
            Matcher match = method.matcher(line);
            List<Member> list = members.computeIfAbsent(owner, key -> new ArrayList<>());
            if (match.matches()) {
                List<String> parameters = match.group(2).isEmpty() ? List.of() : List.of(match.group(2).split(","));
                list.add(new Member(match.group(1), match.group(3), parameters));
                continue;
            }
            match = field.matcher(line);
            if (match.matches()) list.add(new Member(match.group(1), match.group(2), null));
        }
    }

    static Class<?> type(String name) {
        Class<?> plain = simple.get(name);
        if (plain != null) return plain;
        try {
            return Class.forName(hidden.getOrDefault(name, name), false, BlockTables.class.getClassLoader());
        } catch (ClassNotFoundException missing) {
            return null;
        }
    }

    static String nameOf(Class<?> type) {
        String full = known.getOrDefault(type.getName(), type.getName());
        return full.substring(Math.max(full.lastIndexOf('.'), full.lastIndexOf('$')) + 1);
    }

    static String blockClass(Class<?> type) {
        String name = nameOf(type);
        String later = renamed.get(name);
        return later == null || type(WORLD + "block." + later) != null ? name : later;
    }

    static List<Method> methods(String owner, String name) {
        return found.computeIfAbsent(owner + "#" + name, key -> {
            List<Method> list = new ArrayList<>();
            Class<?> type = type(owner);
            if (type == null) return list;
            for (Method method : type.getDeclaredMethods()) {
                if (method.isBridge()) continue;
                boolean named = method.getName().equals(name) && members.isEmpty();
                for (Member member : members.getOrDefault(owner, List.of())) {
                    if (named || member.parameters() == null || !member.name().equals(name)) continue;
                    if (!member.hidden().equals(method.getName())) continue;
                    Class<?>[] wanted = member.parameters().stream().map(BlockTables::type).toArray(Class<?>[]::new);
                    named = Arrays.equals(wanted, method.getParameterTypes());
                }
                if (named) {
                    method.setAccessible(true);
                    list.add(method);
                }
            }
            return list;
        });
    }

    static boolean fits(Class<?>[] types, Object[] values) {
        if (types.length != values.length) return false;
        for (int index = 0; index < types.length; index++) {
            if (values[index] != null && !types[index].isPrimitive() && !types[index].isInstance(values[index])) return false;
        }
        return true;
    }

    static boolean has(String owner, String name, Object... values) {
        return methods(owner, name).stream().anyMatch(method -> fits(method.getParameterTypes(), values));
    }

    static Object call(Object target, String owner, String name, Object... values) {
        for (Method method : methods(owner, name)) {
            if (!fits(method.getParameterTypes(), values)) continue;
            try {
                return method.invoke(target, values);
            } catch (InvocationTargetException inner) {
                throw new RuntimeException(owner + "." + name, inner.getCause());
            } catch (IllegalAccessException denied) {
                throw new RuntimeException(denied);
            }
        }
        throw new IllegalStateException("no " + owner + "." + name + " for " + Arrays.toString(values));
    }

    static Object either(Object target, String owner, String name, Object... values) {
        return has(owner, name) ? call(target, owner, name) : call(target, owner, name, values);
    }

    static Object make(String owner, Object... values) throws Exception {
        for (Constructor<?> maker : type(owner).getDeclaredConstructors()) {
            if (!fits(maker.getParameterTypes(), values)) continue;
            maker.setAccessible(true);
            return maker.newInstance(values);
        }
        throw new IllegalStateException("no constructor of " + owner);
    }

    static boolean is(Object value) {
        return (Boolean) value;
    }

    static Field field(String owner, String name) throws Exception {
        Class<?> type = type(owner);
        if (type == null) return null;
        String real = name;
        for (Member member : members.getOrDefault(owner, List.of())) {
            if (member.parameters() == null && member.name().equals(name)) real = member.hidden();
        }
        for (Field field : type.getDeclaredFields()) {
            if (!field.getName().equals(real)) continue;
            field.setAccessible(true);
            return field;
        }
        return null;
    }

    static Object constant(String owner, String... names) throws Exception {
        for (String name : names) {
            Field field = field(owner, name);
            if (field != null) return field.get(null);
        }
        return null;
    }

    static Object registry(String name) throws Exception {
        Object found = constant("net.minecraft.core.registries.BuiltInRegistries", name);
        return found != null ? found : constant("net.minecraft.core.Registry", name);
    }

    static String key(Object registry, Object value) {
        for (Class<?> type = registry.getClass(); type != null; type = type.getSuperclass()) {
            String owner = known.getOrDefault(type.getName(), type.getName());
            if (has(owner, "getKey", value)) return call(registry, owner, "getKey", value).toString();
        }
        throw new IllegalStateException("no key for " + value);
    }

    static String plain(String name) {
        return name.startsWith("minecraft:") ? name.substring(10) : name;
    }

    static Object builtIn() throws Exception {
        return call(null, "net.minecraft.core.RegistryAccess", "fromRegistryOfRegistries", registry("REGISTRY"));
    }

    static void bindData() throws Exception {
        String components = "net.minecraft.core.component.DataComponentInitializers";
        String tags = "net.minecraft.tags.TagLoader";
        String loader = "net.minecraft.resources.RegistryDataLoader";
        String provider = "net.minecraft.core.HolderLookup$Provider";
        Object initializers = constant("net.minecraft.core.registries.BuiltInRegistries", "DATA_COMPONENT_INITIALIZERS");
        if (initializers == null) return;
        Object pack = call(null, "net.minecraft.server.packs.repository.ServerPacksSource", "createVanillaPackSource");
        String vanilla = "net.minecraft.server.packs.VanillaPackResources";
        Object kind = constant("net.minecraft.server.packs.PackType", "SERVER_DATA");
        if (has(vanilla, "fullResources")) pack = call(pack, vanilla, "fullResources");
        Object files = make("net.minecraft.server.packs.resources.MultiPackResourceManager", kind, List.of(pack));
        Object access = builtIn();
        List<?> pending = (List<?>) call(null, tags, "loadTagsForExistingRegistries", files, access);
        List<?> known = (List<?>) call(null, tags, "buildUpdatedLookups", access, pending);
        Executor here = Runnable::run;
        Object wanted = constant(loader, "WORLD_REGISTRIES", "WORLDGEN_REGISTRIES");
        Object future = call(null, loader, "load", files, known, wanted, here);
        Object world = ((CompletableFuture<?>) future).join();
        Stream<?> all = Stream.concat(known.stream(), (Stream<?>) call(world, provider, "listRegistries"));
        List<?> parts = (List<?>) call(initializers, components, "build", call(null, provider, "create", all));
        for (Object part : pending) call(part, "net.minecraft.core.Registry$PendingTags", "apply");
        for (Object part : parts) call(part, components + "$PendingComponents", "apply");
    }

    static Set<String> tagged(String tag) throws Exception {
        Set<String> names = new HashSet<>();
        for (String folder : List.of("block", "blocks")) {
            String path = "data/minecraft/tags/" + folder + "/" + tag + ".json";
            try (InputStream stream = BlockTables.class.getClassLoader().getResourceAsStream(path)) {
                if (stream == null) continue;
                String text = new String(stream.readAllBytes(), StandardCharsets.UTF_8);
                Matcher match = Pattern.compile("\"(#?)minecraft:([\\w/]+)\"").matcher(text);
                while (match.find()) {
                    if (match.group(1).isEmpty()) names.add(match.group(2));
                    else names.addAll(tagged(match.group(2)));
                }
            }
        }
        return names;
    }

    final Path out;
    final Object getter = constant(WORLD + "EmptyBlockGetter", "INSTANCE");
    final Object origin = constant("net.minecraft.core.BlockPos", "ZERO");
    final Object[] directions = type("net.minecraft.core.Direction").getEnumConstants();
    final Object[] supports = type(WORLD + "block.SupportType").getEnumConstants();
    final Object[] rotations = type(WORLD + "block.Rotation").getEnumConstants();
    final Object[] mirrors = type(WORLD + "block.Mirror").getEnumConstants();
    final Object falling = constant(WORLD + "material.FlowingFluid", "FALLING");
    final Object fire = constant(WORLD + "block.Blocks", "FIRE");
    final Object water = constant(WORLD + "material.Fluids", "WATER");
    final Object flowingWater = constant(WORLD + "material.Fluids", "FLOWING_WATER");
    final Object lava = constant(WORLD + "material.Fluids", "LAVA");
    final Object flowingLava = constant(WORLD + "material.Fluids", "FLOWING_LAVA");
    final Object states = constant(BLOCK, "BLOCK_STATE_REGISTRY");
    final Set<String> loose = tagged("unstable_bottom_center");
    final Object[] wallTests = {
        constant(WORLD + "block.WallBlock", "TEST_SHAPE_POST", "POST_TEST"), null, null, null, null
    };

    BlockTables(Path out) throws Exception {
        this.out = out;
        String wall = WORLD + "block.WallBlock";
        Object sides = constant(wall, "TEST_SHAPES_WALL");
        String[] names = {"NORTH_TEST", "EAST_TEST", "SOUTH_TEST", "WEST_TEST"};
        int[] order = {2, 5, 3, 4};
        for (int side = 0; side < 4; side++) {
            wallTests[side + 1] = sides == null ? constant(wall, names[side]) : ((Map<?, ?>) sides).get(directions[order[side]]);
        }
    }

    Object state(Object state, String name, Object... values) {
        return call(state, STATE, name, values);
    }

    boolean material(Object state, String modern, String old) {
        if (has(STATE, modern)) return is(state(state, modern));
        return is(call(state(state, "getMaterial"), WORLD + "material.Material", old));
    }

    int index(Object state) {
        return (Integer) call(states, "net.minecraft.core.IdMapper", "getId", state);
    }

    long flags(Object state, Object block, String name) {
        Object fluid = state(state, "getFluidState");
        Object kind = call(fluid, FLUID, "getType");
        boolean source = is(call(fluid, FLUID, "isSource"));
        int amount = (Integer) call(fluid, FLUID, "getAmount");
        boolean wet = kind == water || kind == flowingWater;
        boolean hot = kind == lava || kind == flowingLava;
        Object collision = state(state, "getCollisionShape", getter, origin);
        Object outline = state(state, "getShape", getter, origin);
        long bits = 0;
        boolean[] first = {
            is(state(state, "isAir")),
            !is(call(fluid, FLUID, "isEmpty")),
            wet,
            hot,
            source,
            material(state, "liquid", "isLiquid"),
            material(state, "isSolid", "isSolid"),
            is(state(state, "canOcclude")),
            material(state, "canBeReplaced", "isReplaceable"),
            is(state(state, "isRandomlyTicking")),
            is(state(state, "hasBlockEntity")),
            is(either(state, STATE, "isSolidRender", getter, origin)),
        };
        for (int bit = 0; bit < first.length; bit++) if (first[bit]) bits |= 1L << bit;
        bits |= (long) (amount & 15) << 12;
        bits |= (long) ((Integer) state(state, "getLightEmission") & 15) << 16;
        String dampening = methods(STATE, "getLightDampening").isEmpty() ? "getLightBlock" : "getLightDampening";
        bits |= (long) ((Integer) either(state, STATE, dampening, getter, origin) & 15) << 20;
        if (is(either(state, STATE, "propagatesSkylightDown", getter, origin))) bits |= 1L << 24;
        boolean full = is(state(state, "isCollisionShapeFullBlock", getter, origin));
        if (full && !is(call(block, BLOCK, "hasDynamicShape"))) bits |= 1L << 25;
        if (is(state(state, "isFaceSturdy", getter, origin, directions[1]))) bits |= 1L << 26;
        if (is(state(state, "isFaceSturdy", getter, origin, directions[0]))) bits |= 1L << 27;
        for (int side = 0; side < 6; side++) {
            if (is(state(state, "isFaceSturdy", getter, origin, directions[side], supports[0]))) bits |= 1L << 28 + side;
            Object cover = has(STATE, "getFaceOcclusionShape", directions[side])
                    ? state(state, "getFaceOcclusionShape", directions[side])
                    : state(state, "getFaceOcclusionShape", getter, origin, directions[side]);
            if (is(call(null, BLOCK, "isShapeFullBlock", cover))) bits |= 1L << 45 + side;
            if (is(call(null, BLOCK, "isFaceFull", collision, directions[side]))) bits |= 1L << 51 + side;
        }
        if (is(state(state, "isFaceSturdy", getter, origin, directions[1], supports[1]))) bits |= 1L << 34;
        if (is(state(state, "isFaceSturdy", getter, origin, directions[1], supports[2]))) bits |= 1L << 35;
        if (full) bits |= 1L << 36;
        if (is(state(state, "isRedstoneConductor", getter, origin))) bits |= 1L << 37;
        if (is(state(state, "isSuffocating", getter, origin))) bits |= 1L << 38;
        if (wet || hot) bits |= (hot ? 3L : 1L) + (source ? 0 : 1) << 39;
        String holder = WORLD + "block.state.StateHolder";
        boolean falls = falling == null
                ? !source && amount == 8
                : is(call(fluid, holder, "hasProperty", falling)) && is(call(fluid, holder, "getValue", falling));
        if (falls) bits |= 1L << 42;
        if (is(call(collision, SHAPE, "isEmpty"))) bits |= 1L << 43;
        if (is(call(null, BLOCK, "isFaceFull", collision, directions[1]))) bits |= 1L << 44;
        if (!is(call(call(collision, SHAPE, "getFaceShape", directions[1]), SHAPE, "isEmpty"))) bits |= 1L << 57;
        if (type(WORLD + "block.LiquidBlockContainer").isInstance(block)) bits |= 1L << 58;
        if (type(WORLD + "block.SimpleWaterloggedBlock").isInstance(block)) bits |= 1L << 59;
        if (is(call(null, BLOCK, "isShapeFullBlock", outline))) bits |= 1L << 60;
        boolean center = is(state(state, "isFaceSturdy", getter, origin, directions[0], supports[1]));
        if (center && !loose.contains(name)) bits |= 1L << 61;
        if (is(call(fire, WORLD + "block.FireBlock", "canBurn", state))) bits |= 1L << 62;
        if (is(state(state, "isSignalSource"))) bits |= 1L << 63;
        return bits;
    }

    int covers(Object state) {
        int bits = 0;
        for (int kind = 0; kind < 2; kind++) {
            Object shape = state(state, kind == 0 ? "getCollisionShape" : "getShape", getter, origin);
            Object below = call(shape, SHAPE, "getFaceShape", directions[0]);
            for (int part = 0; part < 5; part++) {
                if (is(call(null, WORLD + "block.WallBlock", "isCovered", below, wallTests[part]))) bits |= 1 << 5 * kind + part;
            }
        }
        return bits;
    }

    String instrument(Object state) {
        String notes = WORLD + "block.state.properties.NoteBlockInstrument";
        Object found = null;
        if (has(STATE, "instrument")) {
            found = state(state, "instrument");
        } else if (has(notes, "byState", state)) {
            found = call(null, notes, "byState", state);
        } else {
            Object above = call(null, notes, "byStateAbove", state);
            Object below = call(null, notes, "byStateBelow", state);
            found = ((java.util.Optional<?>) above).orElse(null);
            if (found == null) found = below;
        }
        return (String) call(found, notes, "getSerializedName");
    }

    Object blockEntity(Object block, Object state) {
        String owner = WORLD + "block.EntityBlock";
        if (!type(owner).isInstance(block)) return null;
        for (Class<?> type = block.getClass(); type != null; type = type.getSuperclass()) {
            String name = known.getOrDefault(type.getName(), type.getName());
            if (has(name, "newBlockEntity", origin, state)) return call(block, name, "newBlockEntity", origin, state);
        }
        return null;
    }

    Object saved(Object entity, Object lookup) {
        return has(ENTITY, "saveWithFullMetadata") ? call(entity, ENTITY, "saveWithFullMetadata") : call(entity, ENTITY, "saveWithFullMetadata", lookup);
    }

    void load(Object entity, Object lookup) throws Exception {
        Object empty = make(TAG);
        if (has(ENTITY, "loadWithComponents", empty, lookup)) {
            call(entity, ENTITY, "loadWithComponents", empty, lookup);
        } else if (!methods(ENTITY, "loadWithComponents").isEmpty()) {
            Object quiet = constant("net.minecraft.util.ProblemReporter", "DISCARDING");
            Object input = call(null, WORLD + "storage.TagValueInput", "create", quiet, lookup, empty);
            call(entity, ENTITY, "loadWithComponents", input);
        } else {
            for (Class<?> type = entity.getClass(); type != null; type = type.getSuperclass()) {
                String name = known.getOrDefault(type.getName(), type.getName());
                if (!has(name, "load", empty)) continue;
                call(entity, name, "load", empty);
                return;
            }
        }
    }

    PrintStream table(String name, String note) throws Exception {
        PrintStream stream = new PrintStream(Files.newOutputStream(out.resolve(name)), false, StandardCharsets.UTF_8);
        stream.print("# " + note + "\n");
        return stream;
    }

    void blocks() throws Exception {
        String made = "Written by tools/block_tables.py from the official block classes. Do not edit.";
        String definition = WORLD + "block.state.StateDefinition";
        String property = WORLD + "block.state.properties.Property";
        Object registry = registry("BLOCK");
        Object lookup = null;
        if (!has(ENTITY, "saveWithFullMetadata")) {
            lookup = builtIn();
        }
        Object fresh = make(TAG);
        Object loaded = make(TAG);
        try (PrintStream list = table("blocks.txt", made);
                PrintStream flags = table("block_flags.txt", made);
                PrintStream colors = table("block_colors.txt", made);
                PrintStream shapes = table("block_shapes.txt", made);
                PrintStream classes = table("block_classes.txt", made);
                PrintStream turns = table("block_transforms.txt", made);
                PrintStream instruments = table("block_instruments.txt", made)) {
            for (Object block : (Iterable<?>) registry) {
                String name = plain(key(registry, block));
                Object states = call(block, BLOCK, "getStateDefinition");
                List<?> all = (List<?>) call(states, definition, "getPossibleStates");
                List<String> parts = new ArrayList<>();
                for (Object part : (Collection<?>) call(states, definition, "getProperties")) {
                    List<String> values = new ArrayList<>();
                    for (Object value : (Collection<?>) call(part, property, "getPossibleValues")) {
                        for (Class<?> type = part.getClass(); ; type = type.getSuperclass()) {
                            String owner = known.getOrDefault(type.getName(), type.getName());
                            if (!has(owner, "getName", value) || Modifier.isAbstract(methods(owner, "getName").get(0).getModifiers())) continue;
                            values.add((String) call(part, owner, "getName", value));
                            break;
                        }
                    }
                    parts.add(call(part, property, "getName") + "=" + String.join(",", values));
                }
                Object usual = call(block, BLOCK, "defaultBlockState");
                list.print(name + "|" + String.join(";", parts) + "|" + all.indexOf(usual) + "\n");
                List<String> chain = new ArrayList<>();
                for (Class<?> type = block.getClass(); type != type(BLOCK).getSuperclass(); type = type.getSuperclass()) chain.add(blockClass(type));
                classes.print(name + "=" + String.join(">", chain) + "\n");
                String sound = instrument(usual);
                if (!sound.equals("harp")) instruments.print(name + "=" + sound + "\n");
                for (Object state : all) {
                    flags.print(Long.toHexString(flags(state, block, name)) + "\n");
                    shapes.print(Integer.toHexString(covers(state)) + "\n");
                    Object color = state(state, "getMapColor", getter, origin);
                    String paint = type(WORLD + "material.MapColor") != null ? WORLD + "material.MapColor" : WORLD + "material.MaterialColor";
                    colors.print(Integer.toHexString(field(paint, "col").getInt(color)) + "\n");
                    int own = index(state);
                    int[] turned = new int[5];
                    for (int turn = 1; turn < 4; turn++) turned[turn - 1] = index(state(state, "rotate", rotations[turn]));
                    for (int flip = 1; flip < 3; flip++) turned[flip + 2] = index(state(state, "mirror", mirrors[flip]));
                    if (Arrays.stream(turned).anyMatch(other -> other != own)) {
                        turns.print(own + ":" + turned[0] + "," + turned[1] + "," + turned[2] + "," + turned[3] + "," + turned[4] + "\n");
                    }
                }
                Object entity = blockEntity(block, usual);
                if (entity == null) continue;
                call(fresh, TAG, "put", name, saved(entity, lookup));
                load(entity, lookup);
                call(loaded, TAG, "put", name, saved(entity, lookup));
            }
        }
        Object root = make(TAG);
        call(root, TAG, "put", "fresh", fresh);
        call(root, TAG, "put", "loaded", loaded);
        try (OutputStream stream = Files.newOutputStream(out.resolve("block_entities.nbt"))) {
            call(null, "net.minecraft.nbt.NbtIo", "writeCompressed", root, stream);
        }
    }

    void entities() throws Exception {
        String suppliers = "net.minecraft.world.entity.ai.attributes.DefaultAttributes";
        String instance = "net.minecraft.world.entity.ai.attributes.AttributeInstance";
        Field instances = field("net.minecraft.world.entity.ai.attributes.AttributeSupplier", "instances");
        Object types = registry("ENTITY_TYPE");
        Object attributes = registry("ATTRIBUTE");
        Map<String, String> lines = new TreeMap<>();
        for (Object kind : (Iterable<?>) types) {
            if (!is(call(null, suppliers, "hasSupplier", kind))) continue;
            Map<String, String> values = new TreeMap<>();
            for (Map.Entry<?, ?> entry : ((Map<?, ?>) instances.get(call(null, suppliers, "getSupplier", kind))).entrySet()) {
                Object attribute = entry.getKey();
                Class<?> holder = type("net.minecraft.core.Holder");
                if (holder.isInstance(attribute)) attribute = call(attribute, "net.minecraft.core.Holder$Reference", "value");
                double base = (Double) call(entry.getValue(), instance, "getBaseValue");
                values.put(key(attributes, attribute), Long.toHexString(Double.doubleToRawLongBits(base)));
            }
            StringBuilder line = new StringBuilder();
            values.forEach((name, value) -> line.append(line.isEmpty() ? "" : ",").append(name).append("=").append(value));
            lines.put(key(types, kind), line.toString());
        }
        try (PrintStream list = table("entity_attributes.txt", "Written by tools/block_tables.py from the official entity classes. Do not edit.")) {
            lines.forEach((name, line) -> list.print(name + "|" + line + "\n"));
        }
    }

    void items() throws Exception {
        String item = "net.minecraft.world.item.Item";
        Object registry = registry("ITEM");
        Object component = constant("net.minecraft.core.component.DataComponents", "ENCHANTABLE");
        try (PrintStream list = table("item_enchantable.txt", "Written by tools/block_tables.py from the official item classes. Do not edit.")) {
            for (Object value : (Iterable<?>) registry) {
                int power = 0;
                if (component != null) {
                    Object stack = call(value, item, "getDefaultInstance");
                    Object parts = call(stack, "net.minecraft.world.item.ItemStack", "getComponents");
                    Object found = null;
                    for (Class<?> type = parts.getClass(); type != null && found == null; type = type.getSuperclass()) {
                        String owner = known.getOrDefault(type.getName(), type.getName());
                        if (has(owner, "get", component)) {
                            found = call(parts, owner, "get", component);
                            break;
                        }
                    }
                    if (found != null) power = (Integer) call(found, "net.minecraft.world.item.enchantment.Enchantable", "value");
                } else {
                    for (Class<?> type = value.getClass(); type != null; type = type.getSuperclass()) {
                        String owner = known.getOrDefault(type.getName(), type.getName());
                        if (!has(owner, "getEnchantmentValue")) continue;
                        power = (Integer) call(value, owner, "getEnchantmentValue");
                        break;
                    }
                }
                if (power > 0) list.print(key(registry, value) + "=" + power + "\n");
            }
        }
    }

    void bindBlockTags() throws Exception {
        String owner = "net.minecraft.tags.BlockTags";
        Class<?> kind = type("net.minecraft.tags.TagKey");
        Map<String, List<Object>> wanted = new HashMap<>();
        for (Field field : type(owner).getDeclaredFields()) {
            if (field.getType() != kind) continue;
            field.setAccessible(true);
            Object tag = field.get(null);
            String place = plain(call(tag, "net.minecraft.tags.TagKey", "location").toString());
            for (String name : tagged(place)) wanted.computeIfAbsent(name, key -> new ArrayList<>()).add(tag);
        }
        Object registry = registry("BLOCK");
        for (Object block : (Iterable<?>) registry) {
            Object holder = call(block, BLOCK, "builtInRegistryHolder");
            List<Object> tags = wanted.getOrDefault(plain(key(registry, block)), List.of());
            call(holder, "net.minecraft.core.Holder$Reference", "bindTags", tags);
        }
    }

    static String oneOf(Object value, String... places) throws Exception {
        for (String name : List.of("ON_GROUND", "IN_WATER", "IN_LAVA", "NO_RESTRICTIONS")) {
            for (String place : places) if (type(place) != null && constant(place, name) == value) return name;
        }
        throw new IllegalStateException("unknown placement " + value);
    }

    String boxes(Object shape, double[] shift) throws Exception {
        List<String> parts = new ArrayList<>();
        for (Object box : (List<?>) call(shape, SHAPE, "toAabbs")) {
            StringBuilder part = new StringBuilder();
            String[] edges = {"minX", "minY", "minZ", "maxX", "maxY", "maxZ"};
            for (int edge = 0; edge < 6; edge++) {
                double place = field("net.minecraft.world.phys.AABB", edges[edge]).getDouble(box) - shift[edge % 3];
                part.append(edge == 0 ? "" : " ").append(Math.round(place * 1e6) / 1e6);
            }
            parts.add(part.toString());
        }
        return String.join(";", parts);
    }

    void spawns() throws Exception {
        String kinds = "net.minecraft.world.entity.EntityType";
        String placements = "net.minecraft.world.entity.SpawnPlacements";
        String spawner = WORLD + "NaturalSpawner";
        String point = "net.minecraft.world.phys.Vec3";
        Object walking = constant(WORLD + "pathfinder.PathComputationType", "LAND");
        Object creature = constant("net.minecraft.world.entity.MobCategory", "CREATURE");
        Object aside = make("net.minecraft.core.BlockPos", 3, 0, 7);
        Object types = registry("ENTITY_TYPE");
        List<Object> animals = new ArrayList<>();
        for (Object kind : (Iterable<?>) types) if (call(kind, kinds, "getCategory") == creature) animals.add(kind);
        if (constant("net.minecraft.core.registries.BuiltInRegistries", "DATA_COMPONENT_INITIALIZERS") == null) bindBlockTags();
        Map<String, Integer> shapes = new LinkedHashMap<>();
        Map<String, Integer> kindsOfState = new LinkedHashMap<>();
        Map<String, Integer> kindsOfBlock = new LinkedHashMap<>();
        List<String> blocks = new ArrayList<>();
        for (Object block : (Iterable<?>) registry("BLOCK")) {
            List<Integer> states = new ArrayList<>();
            for (Object state : (List<?>) call(call(block, BLOCK, "getStateDefinition"), WORLD + "block.state.StateDefinition", "getPossibleStates")) {
                Object fluid = state(state, "getFluidState");
                long ground = 0;
                long space = 0;
                for (int index = 0; index < animals.size(); index++) {
                    Object animal = animals.get(index);
                    if (is(state(state, "isValidSpawn", getter, origin, animal))) ground |= 1L << index;
                    if (is(call(null, spawner, "isValidEmptySpawnBlock", getter, origin, state, fluid, animal))) space |= 1L << index;
                }
                boolean open = has(STATE, "isPathfindable", walking)
                        ? is(state(state, "isPathfindable", walking))
                        : is(state(state, "isPathfindable", getter, origin, walking));
                Object shape = state(state, "getCollisionShape", getter, origin);
                double[] still = new double[3];
                String box = boxes(shape, still);
                boolean moves = !box.equals(boxes(state(state, "getCollisionShape", getter, aside), still));
                if (moves) {
                    Object offset = has(STATE, "getOffset", origin) ? state(state, "getOffset", origin) : state(state, "getOffset", getter, origin);
                    String[] axes = {"x", "y", "z"};
                    for (int axis = 0; axis < 3; axis++) still[axis] = field(point, axes[axis]).getDouble(offset);
                    box = boxes(shape, still);
                }
                float reach = 0;
                if (moves) reach = (Float) call(block, "net.minecraft.world.level.block.state.BlockBehaviour", "getMaxHorizontalOffset");
                int number = shapes.computeIfAbsent(box, key -> shapes.size());
                String line = Long.toHexString(ground) + " " + Long.toHexString(space) + " " + (open ? 1 : 0) + " " + number + " " + reach;
                states.add(kindsOfState.computeIfAbsent(line, key -> kindsOfState.size()));
            }
            StringBuilder runs = new StringBuilder();
            for (int from = 0, to; from < states.size(); from = to) {
                to = from + 1;
                while (to < states.size() && states.get(to).equals(states.get(from))) to++;
                runs.append(from == 0 ? "" : " ").append(states.get(from)).append(to == from + 1 ? "" : "*" + (to - from));
            }
            blocks.add(String.valueOf(kindsOfBlock.computeIfAbsent(runs.toString(), key -> kindsOfBlock.size())));
        }
        try (PrintStream list = table("spawns.txt", "Written by tools/block_tables.py from the official entity and block classes. Do not edit.")) {
            for (Object animal : animals) {
                Object place = call(null, placements, "getPlacementType", animal);
                Object map = call(null, placements, "getHeightmapType", animal);
                list.print(plain(key(types, animal)) + " " + call(animal, kinds, "getWidth") + " " + call(animal, kinds, "getHeight") + " "
                        + oneOf(place, placements + "$Type", "net.minecraft.world.entity.SpawnPlacementTypes") + " "
                        + call(map, WORLD + "levelgen.Heightmap$Types", "getSerializationKey") + "\n");
            }
            list.print("\n");
            for (String shape : shapes.keySet()) list.print((shape.isEmpty() ? "-" : shape) + "\n");
            for (Map<String, Integer> kind : List.of(kindsOfState, kindsOfBlock)) list.print("\n" + String.join("\n", kind.keySet()) + "\n");
            list.print("\n" + String.join(" ", blocks) + "\n");
        }
    }

    public static void main(String[] args) throws Exception {
        if (!args[1].equals("-")) readNames(Path.of(args[1]));
        PrintStream console = System.out;
        call(null, "net.minecraft.SharedConstants", "tryDetectVersion");
        call(null, "net.minecraft.server.Bootstrap", "bootStrap");
        bindData();
        Path out = Path.of(args[0]);
        Files.createDirectories(out);
        BlockTables tables = new BlockTables(out);
        if (args[2].equals("all")) {
            tables.blocks();
            tables.entities();
            tables.items();
        }
        tables.spawns();
        console.println("done");
        console.flush();
        Runtime.getRuntime().halt(0);
    }
}
