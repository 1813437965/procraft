//! Every shader the app makes, as a Vulkan device takes it: written as SPIR-V by naga, as wgpu's
//! Vulkan backend writes it for each pipeline's entry point, and its image reads checked for
//! shapes a driver's compiler may not follow.
//!
//! A Mali-G715's Vulkan compiler (driver r54p3) crashed the app making the Liquify pipelines once
//! their two reads of the copy sat in a helper that returned early: the copy read as it is in the
//! branch that returned, and read through its sampler after it. The crash was a null pointer where
//! the compiler traces the image a read takes back to its variable, asking whether it is a YUV
//! image (one read through a Y'CbCr conversion, a plain 2D image as a rule). The same shape on an
//! array of images (the smudge passes' brush shapes and grains) compiled there in the builds
//! before.
//!
//! So here every read's image and sampler come straight from a load of their variable in the
//! function that reads them (never through an OpPhi, an OpSelect, a copy or a function's
//! parameter); no function that returns early reads a plain 2D image's load both as it is and
//! through a sampler, in different blocks; and the Liquify passes read the copy in their entry
//! point itself, in one block.

use std::collections::{HashMap, HashSet};

use wgpu::naga;

use crate::gles_shaders::SHADERS;

// the SPIR-V instructions looked at, by number
const OP_NAME: u16 = 5;
const OP_ENTRY_POINT: u16 = 15;
const OP_TYPE_IMAGE: u16 = 25;
const OP_FUNCTION: u16 = 54;
const OP_FUNCTION_PARAMETER: u16 = 55;
const OP_FUNCTION_END: u16 = 56;
const OP_FUNCTION_CALL: u16 = 57;
const OP_VARIABLE: u16 = 59;
const OP_LOAD: u16 = 61;
const OP_DECORATE: u16 = 71;
const OP_COPY_OBJECT: u16 = 83;
const OP_SAMPLED_IMAGE: u16 = 86;
const OP_IMAGE_FETCH: u16 = 95;
const OP_IMAGE_READ: u16 = 98;
const OP_IMAGE_WRITE: u16 = 99;
const OP_IMAGE: u16 = 100;
const OP_IMAGE_QUERY_SIZE_LOD: u16 = 103;
const OP_IMAGE_QUERY_SIZE: u16 = 104;
const OP_IMAGE_QUERY_LOD: u16 = 105;
const OP_IMAGE_QUERY_LEVELS: u16 = 106;
const OP_IMAGE_QUERY_SAMPLES: u16 = 107;
const OP_SELECT: u16 = 169;
const OP_PHI: u16 = 245;
const OP_SELECTION_MERGE: u16 = 247;
const OP_LABEL: u16 = 248;
const OP_BRANCH: u16 = 249;
const OP_BRANCH_CONDITIONAL: u16 = 250;
const OP_RETURN: u16 = 253;
const OP_RETURN_VALUE: u16 = 254;

/// The storage class of images and samplers.
const UNIFORM_CONSTANT: u32 = 0;

/// The decorations naming a variable's binding.
const BINDING: u32 = 33;
const DESCRIPTOR_SET: u32 = 34;

/// Whether `op` samples an image: its operand a sampled image (OpImageSample*, OpImage*Gather).
fn samples(op: u16) -> bool {
    (87..=97).contains(&op) && op != OP_IMAGE_FETCH
}

/// Whether `op` takes a sampled image (made by OpSampledImage in the same block).
fn takes_sampled(op: u16) -> bool {
    samples(op) || op == OP_IMAGE_QUERY_LOD || op == OP_IMAGE
}

/// Whether `op` takes an image itself as its first operand after its result.
fn takes_image(op: u16) -> bool {
    matches!(
        op,
        OP_IMAGE_FETCH
            | OP_IMAGE_READ
            | OP_IMAGE_QUERY_SIZE_LOD
            | OP_IMAGE_QUERY_SIZE
            | OP_IMAGE_QUERY_LEVELS
            | OP_IMAGE_QUERY_SAMPLES
    )
}

/// Whether `op` puts a result id second (after its result type): the instructions looked at.
fn has_result(op: u16) -> bool {
    matches!(
        op,
        OP_FUNCTION
            | OP_FUNCTION_PARAMETER
            | OP_FUNCTION_CALL
            | OP_VARIABLE
            | OP_LOAD
            | OP_COPY_OBJECT
            | OP_SAMPLED_IMAGE
            | OP_SELECT
            | OP_PHI
    ) || takes_sampled(op)
        || takes_image(op)
}

/// The name of an instruction looked at, for what is told.
fn op_name(op: u16) -> String {
    let name = match op {
        OP_FUNCTION => "OpFunction",
        OP_FUNCTION_PARAMETER => "OpFunctionParameter",
        OP_FUNCTION_END => "OpFunctionEnd",
        OP_FUNCTION_CALL => "OpFunctionCall",
        OP_VARIABLE => "OpVariable",
        OP_LOAD => "OpLoad",
        OP_COPY_OBJECT => "OpCopyObject",
        OP_SAMPLED_IMAGE => "OpSampledImage",
        87 => "OpImageSampleImplicitLod",
        88 => "OpImageSampleExplicitLod",
        OP_IMAGE_FETCH => "OpImageFetch",
        96 => "OpImageGather",
        OP_IMAGE_READ => "OpImageRead",
        OP_IMAGE_WRITE => "OpImageWrite",
        OP_IMAGE => "OpImage",
        OP_IMAGE_QUERY_SIZE_LOD => "OpImageQuerySizeLod",
        OP_IMAGE_QUERY_SIZE => "OpImageQuerySize",
        OP_IMAGE_QUERY_LEVELS => "OpImageQueryLevels",
        OP_SELECT => "OpSelect",
        OP_PHI => "OpPhi",
        OP_SELECTION_MERGE => "OpSelectionMerge",
        OP_LABEL => "OpLabel",
        OP_BRANCH => "OpBranch",
        OP_BRANCH_CONDITIONAL => "OpBranchConditional",
        OP_RETURN => "OpReturn",
        OP_RETURN_VALUE => "OpReturnValue",
        op => return format!("Op{op}"),
    };
    name.to_owned()
}

/// One instruction: its opcode and the words after it.
struct Inst {
    op: u16,
    words: Vec<u32>,
}

/// A function: its id, its blocks (each its instructions, by index) and how many returns it has.
struct Function {
    id: u32,
    blocks: Vec<Vec<usize>>,
    returns: usize,
}

/// Where an id is made: its instruction (by index), and its function and block (none: the
/// module's own).
#[derive(Clone, Copy)]
struct Def {
    inst: usize,
    at: Option<(usize, usize)>,
}

/// A SPIR-V module, read as far as the checks need it.
struct Spirv {
    insts: Vec<Inst>,
    functions: Vec<Function>,
    defs: HashMap<u32, Def>,
    /// The image and sampler variables, each by its group and binding.
    handles: HashMap<u32, (u32, u32)>,
    /// The image types that are plain 2D images (not arrays, cubes or 3D).
    plain_2d: HashSet<u32>,
    /// The entry point's function, by index.
    entry: Option<usize>,
    /// What ids are called, where naga named them (with `WriterFlags::DEBUG`).
    names: HashMap<u32, String>,
}

impl Spirv {
    fn read(words: &[u32]) -> Spirv {
        assert_eq!(words.first(), Some(&0x0723_0203), "not SPIR-V");
        let mut insts = Vec::new();
        let mut at = 5;
        while at < words.len() {
            let count = (words[at] >> 16) as usize;
            let op = (words[at] & 0xffff) as u16;
            assert!(count > 0 && at + count <= words.len(), "an instruction cut short at word {at}");
            insts.push(Inst { op, words: words[at + 1..at + count].to_vec() });
            at += count;
        }
        let mut functions: Vec<Function> = Vec::new();
        let mut current: Option<usize> = None;
        let mut defs = HashMap::new();
        let mut variables = HashSet::new();
        let (mut sets, mut bindings) = (HashMap::new(), HashMap::new());
        let mut names = HashMap::new();
        let mut entry_id = None;
        let mut plain_2d = HashSet::new();
        for (index, inst) in insts.iter().enumerate() {
            let w = &inst.words;
            match inst.op {
                // (result, sampled type, dimension, depth, arrayed, ...): 2D is 1
                OP_TYPE_IMAGE if w.len() >= 5 && w[2] == 1 && w[4] == 0 => {
                    plain_2d.insert(w[0]);
                }
                OP_NAME => {
                    if let Some((&id, text)) = w.split_first() {
                        names.insert(id, string(text));
                    }
                }
                OP_ENTRY_POINT => entry_id = w.get(1).copied(),
                OP_DECORATE if w.len() >= 3 && w[1] == DESCRIPTOR_SET => {
                    sets.insert(w[0], w[2]);
                }
                OP_DECORATE if w.len() >= 3 && w[1] == BINDING => {
                    bindings.insert(w[0], w[2]);
                }
                OP_VARIABLE if current.is_none() && w.get(2) == Some(&UNIFORM_CONSTANT) => {
                    variables.insert(w[1]);
                }
                OP_FUNCTION => {
                    functions.push(Function { id: w[1], blocks: Vec::new(), returns: 0 });
                    current = Some(functions.len() - 1);
                }
                OP_LABEL => {
                    if let Some(f) = current {
                        functions[f].blocks.push(Vec::new());
                    }
                }
                OP_RETURN | OP_RETURN_VALUE => {
                    if let Some(f) = current {
                        functions[f].returns += 1;
                    }
                }
                _ => {}
            }
            let at = current.and_then(|f| functions[f].blocks.len().checked_sub(1).map(|b| (f, b)));
            if let Some((f, b)) = at {
                functions[f].blocks[b].push(index);
            }
            if has_result(inst.op)
                && let Some(&id) = w.get(1)
            {
                defs.insert(id, Def { inst: index, at });
            }
            if inst.op == OP_FUNCTION_END {
                current = None;
            }
        }
        let handles = variables
            .into_iter()
            .map(|v| (v, (sets.get(&v).copied().unwrap_or(u32::MAX), bindings.get(&v).copied().unwrap_or(u32::MAX))))
            .collect();
        let entry = functions.iter().position(|f| Some(f.id) == entry_id);
        Spirv { insts, functions, defs, handles, plain_2d, entry, names }
    }

    /// What id `id` is called: its name, else its number.
    fn name(&self, id: u32) -> String {
        self.names.get(&id).map_or_else(|| format!("%{id}"), |n| format!("%{n}"))
    }

    fn function_name(&self, f: usize) -> String {
        if Some(f) == self.entry {
            "the entry point".to_owned()
        } else {
            format!("helper {}", self.name(self.functions[f].id))
        }
    }
}

/// A literal string's text from its words.
fn string(words: &[u32]) -> String {
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).take_while(|&b| b != 0).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The image and sampler variables of `module`, by group and binding: their names.
fn handle_names(module: &naga::Module) -> HashMap<(u32, u32), String> {
    module
        .global_variables
        .iter()
        .filter(|(_, g)| g.space == naga::AddressSpace::Handle)
        .filter_map(|(_, g)| Some(((g.binding.as_ref()?.group, g.binding.as_ref()?.binding), g.name.clone()?)))
        .collect()
}

/// A load of an image or sampler: its variable, and the blocks it is read in (function, block).
type Reads = (u32, HashSet<(usize, usize)>);

/// What the checks find wrong in one entry point's SPIR-V (`name` for the lines), each a line; the
/// image and sampler variables `in_entry` (by name, of `names`) are to be read in the entry point
/// itself, each load of them in one block.
fn shape_faults(spirv: &Spirv, name: &str, names: &HashMap<(u32, u32), String>, in_entry: &[&str]) -> Vec<String> {
    let mut faults = Vec::new();
    let variable_name =
        |v: u32| spirv.handles.get(&v).and_then(|b| names.get(b)).map_or_else(|| spirv.name(v), Clone::clone);
    // where a handle an image instruction in function `f` takes comes from: none if straight from
    // a load of its variable in that function, else what carries it there
    let traced = |id: u32, f: usize, what: &str, at: &str| -> Result<u32, String> {
        let Some(def) = spirv.defs.get(&id) else { return Err(format!("{at}: its {what} is made nowhere")) };
        let inst = &spirv.insts[def.inst];
        match inst.op {
            OP_LOAD if inst.words.get(2).is_some_and(|p| spirv.handles.contains_key(p)) => {
                if def.at.map(|(lf, _)| lf) == Some(f) {
                    Ok(inst.words[2])
                } else {
                    Err(format!("{at}: its {what} ({}) is loaded in another function", variable_name(inst.words[2])))
                }
            }
            // (a texture handed to a function comes as a pointer to it, loaded there)
            OP_LOAD
                if inst.words.get(2).and_then(|p| spirv.defs.get(p)).map(|d| spirv.insts[d.inst].op)
                    == Some(OP_FUNCTION_PARAMETER) =>
            {
                Err(format!("{at}: its {what} comes through a function's parameter (OpFunctionParameter)"))
            }
            op => {
                Err(format!("{at}: its {what} comes through {}, not straight from a load of its variable", op_name(op)))
            }
        }
    };
    // the blocks each load of an image or sampler is read in, and its variable; and the blocks
    // each image's load is read in as it is (fetched) and through a sampler
    let mut read_in: HashMap<u32, Reads> = HashMap::new();
    let mut fetched: HashMap<u32, HashSet<usize>> = HashMap::new();
    let mut sampled: HashMap<u32, HashSet<usize>> = HashMap::new();
    for (f, function) in spirv.functions.iter().enumerate() {
        for (b, block) in function.blocks.iter().enumerate() {
            for &index in block {
                let inst = &spirv.insts[index];
                let at = format!("{name}: {} in {}", op_name(inst.op), spirv.function_name(f));
                let handles: Vec<(&str, u32)> = if inst.op == OP_SAMPLED_IMAGE {
                    vec![("image", inst.words[2]), ("sampler", inst.words[3])]
                } else if takes_sampled(inst.op) {
                    // a sampled image: made in the same block (checked in turn as an OpSampledImage)
                    let made = spirv.defs.get(&inst.words[2]).map(|d| (spirv.insts[d.inst].op, d.at));
                    if made != Some((OP_SAMPLED_IMAGE, Some((f, b)))) {
                        faults.push(format!("{at}: its sampled image isn't made by an OpSampledImage in its block"));
                    }
                    continue;
                } else if takes_image(inst.op) {
                    vec![("image", inst.words[2])]
                } else if inst.op == OP_IMAGE_WRITE {
                    vec![("image", inst.words[0])]
                } else {
                    continue;
                };
                for (what, id) in handles {
                    match traced(id, f, what, &at) {
                        Ok(variable) => {
                            read_in.entry(id).or_insert_with(|| (variable, HashSet::new())).1.insert((f, b));
                            if inst.op == OP_SAMPLED_IMAGE && what == "image" {
                                sampled.entry(id).or_default().insert(b);
                            } else if matches!(inst.op, OP_IMAGE_FETCH | OP_IMAGE_READ) {
                                fetched.entry(id).or_default().insert(b);
                            }
                        }
                        Err(fault) => faults.push(fault),
                    }
                }
            }
        }
    }
    let mut loads: Vec<(&u32, &Reads)> = read_in.iter().collect();
    loads.sort_by_key(|(load, _)| **load);
    for (load, (variable, _)) in &loads {
        let Some(def) = spirv.defs.get(load) else { continue };
        let Some((f, _)) = def.at else { continue };
        let returns = spirv.functions[f].returns;
        let plain = spirv.insts[def.inst].words.first().is_some_and(|ty| spirv.plain_2d.contains(ty));
        let (Some(fetched), Some(sampled)) = (fetched.get(load), sampled.get(load)) else { continue };
        if returns > 1 && plain && fetched.union(sampled).count() > 1 {
            faults.push(format!(
                "{name}: {} returns early ({returns} returns) and reads {} as it is and through a sampler in \
                 different blocks",
                spirv.function_name(f),
                variable_name(*variable),
            ));
        }
    }
    for &wanted in in_entry {
        let of_it: Vec<_> = loads.iter().filter(|(_, (v, _))| variable_name(*v) == wanted).collect();
        if of_it.is_empty() {
            faults.push(format!("{name}: {wanted} is read nowhere"));
        }
        for (_, (_, blocks)) in of_it {
            if blocks.iter().any(|(f, _)| Some(*f) != spirv.entry) {
                faults.push(format!("{name}: {wanted} is read in a helper, not the entry point"));
            }
            if blocks.len() > 1 {
                faults.push(format!("{name}: {wanted} is read in {} blocks, not straight through", blocks.len()));
            }
        }
    }
    faults
}

/// The SPIR-V wgpu's Vulkan backend writes for entry point `entry` of `module` (`info` its
/// validation): SPIR-V `version`, images read unchecked (`robust`: the device checks them, as one
/// with robust image access does) or clamped by the shader, `named` with naga's debug names or not
/// (as wgpu writes it with the instance's debug flag or without).
fn spirv_of(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    entry: &naga::EntryPoint,
    version: (u8, u8),
    robust: bool,
    named: bool,
) -> Result<Vec<u32>, String> {
    use naga::back::spv;
    use naga::proc::BoundsCheckPolicy;
    let (module, info) = naga::back::pipeline_constants::process_overrides(
        module,
        info,
        Some((entry.stage, entry.name.as_str())),
        &naga::back::PipelineConstants::default(),
    )
    .map_err(|e| format!("its overrides: {e}"))?;
    let mut flags = spv::WriterFlags::LABEL_VARYINGS | spv::WriterFlags::FORCE_POINT_SIZE;
    flags.set(spv::WriterFlags::DEBUG, named);
    let options = spv::Options {
        lang_version: version,
        flags,
        capabilities: None,
        bounds_check_policies: naga::proc::BoundsCheckPolicies {
            index: BoundsCheckPolicy::Restrict,
            buffer: BoundsCheckPolicy::Restrict,
            image_load: if robust { BoundsCheckPolicy::Unchecked } else { BoundsCheckPolicy::Restrict },
            binding_array: BoundsCheckPolicy::Unchecked,
        },
        force_loop_bounding: true,
        ..Default::default()
    };
    let pipeline = spv::PipelineOptions { shader_stage: entry.stage, entry_point: entry.name.clone() };
    spv::write_vec(&module, &info, &options, Some(&pipeline)).map_err(|e| e.to_string())
}

/// The image and sampler variables an entry point is to read in itself, in one block: the
/// Liquify passes' copy and its sampler.
fn read_in_entry(label: &str, entry: &str) -> &'static [&'static str] {
    match (label, entry) {
        ("filter", "fs_liquified" | "fs_liquified_bits") => &["src", "smp"],
        _ => &[],
    }
}

/// `source` (the module `label`) parsed and validated.
fn parsed(label: &str, source: &str) -> Result<(naga::Module, naga::valid::ModuleInfo), String> {
    let module =
        naga::front::wgsl::parse_str(source).map_err(|e| format!("{label}: parsing: {}", e.emit_to_string(source)))?;
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|e| format!("{label}: validating: {e}"))?;
    Ok((module, info))
}

/// What the checks find wrong in each entry point of `source` (the module `label`), at the SPIR-V
/// versions, image checks and debug names a Vulkan device may be given; how many SPIR-V modules
/// were written.
fn faults_of(label: &str, source: &str) -> (Vec<String>, usize) {
    match parsed(label, source) {
        Ok((module, info)) => faults_in(label, &module, &info),
        Err(e) => (vec![e], 0),
    }
}

/// [`faults_of`] for a module already read (`label` its name).
fn module_faults(label: &str, module: &naga::Module) -> (Vec<String>, usize) {
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(module);
    match info {
        Ok(info) => faults_in(label, module, &info),
        Err(e) => (vec![format!("{label}: validating: {e}")], 0),
    }
}

/// [`faults_of`] for a module and its validation.
fn faults_in(label: &str, module: &naga::Module, info: &naga::valid::ModuleInfo) -> (Vec<String>, usize) {
    let names = handle_names(module);
    let (mut faults, mut written) = (Vec::new(), 0);
    for entry in &module.entry_points {
        for version in [(1, 3), (1, 6)] {
            for robust in [true, false] {
                for named in [false, true] {
                    let name = format!(
                        "{label}: {} (SPIR-V {}.{}, robust {robust}, named {named})",
                        entry.name, version.0, version.1
                    );
                    match spirv_of(module, info, entry, version, robust, named) {
                        Ok(words) => {
                            written += 1;
                            let spirv = Spirv::read(&words);
                            faults.extend(shape_faults(&spirv, &name, &names, read_in_entry(label, &entry.name)));
                        }
                        Err(e) => faults.push(format!("{name}: writing SPIR-V: {e}")),
                    }
                }
            }
        }
    }
    (faults, written)
}

/// Every shader the app makes, every entry point, at SPIR-V 1.3 and 1.6, with images checked by
/// the device or by the shader, with debug names and without: each read's image and sampler come
/// straight from a load of their variable in the function reading them, no function that returns
/// early reads a plain 2D image's load as it is and through a sampler in different blocks, and the
/// Liquify passes read the copy in their entry point, in one block (see the module's note).
#[test]
fn every_shaders_image_reads_take_their_images_straight_from_their_variables() {
    let (mut faults, mut written) = (Vec::new(), 0);
    for (label, source) in SHADERS {
        let (f, w) = faults_of(label, source);
        faults.extend(f);
        written += w;
    }
    // (and each pipeline the canvas is shown by: its display's shader with each average's
    // constants)
    let more = [
        ("drawn copy of floats".to_owned(), crate::stale::drawn_copy_source(false)),
        ("drawn copy of unsigned integers".to_owned(), crate::stale::drawn_copy_source(true)),
        ("float reads check".to_owned(), crate::float_reads::CHECK.to_owned()),
        ("smudge window check".to_owned(), crate::canvas::window_check::CHECK.to_owned()),
    ];
    for (label, source) in more.into_iter().chain(crate::canvas::display_sources()) {
        let (f, w) = faults_of(&label, &source);
        faults.extend(f);
        written += w;
    }
    println!("{written} SPIR-V modules written, {} faults", faults.len());
    assert!(written > 1000, "only {written} SPIR-V modules written");
    assert!(faults.is_empty(), "image reads in shapes a driver may not follow:\n{}", faults.join("\n"));
}

/// Every plugin template, joined to the least code of its kind, and every bundled plugin's shader
/// code passes the same checks: a driver's compiler crashing on a plugin's shader takes the app
/// down as surely as on the app's own.
#[test]
fn every_plugin_shaders_image_reads_take_their_images_straight_from_their_variables() {
    let (modules, files) = crate::gles_shaders::plugin_modules();
    let (mut faults, mut written) = (Vec::new(), 0);
    for (label, read) in &modules {
        match read {
            Ok(module) => {
                let (f, w) = module_faults(label, module);
                faults.extend(f);
                written += w;
            }
            Err(why) => faults.push(format!("{label}: {why}")),
        }
    }
    println!("{files} bundled plugin shaders: {written} SPIR-V modules written, {} faults", faults.len());
    assert!(files >= 40, "only {files} bundled plugin shaders found");
    assert!(faults.is_empty(), "image reads in shapes a driver may not follow:\n{}", faults.join("\n"));
}

/// The checks find the shape the Mali-G715's compiler crashed on (the Liquify pass with its reads
/// of the copy in a helper that returned early, one read in the branch and one after it, as it was
/// first written to read a still pixel exactly) and a texture handed to a helper as a parameter;
/// the pass as it is now, both reads straight through in the entry point and one chosen, passes,
/// and so does the crash's shape on an array of images.
#[test]
fn the_shape_the_mali_compiler_crashed_on_is_found() {
    let head = "@group(0) @binding(0) var src: texture_2d<f32>;\n@group(0) @binding(1) var smp: sampler;\n";
    let helper = format!(
        "{head}fn liquified(p: vec2<f32>, offset: vec2<f32>) -> vec4<f32> {{
            let i = vec2<i32>(p);
            if (all(offset == vec2<f32>(0.0))) {{
                return textureLoad(src, i, 0);
            }}
            return textureSampleLevel(src, smp, (p + offset) / 64.0, 0.0);
        }}
        @fragment
        fn fs_liquified(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {{
            return liquified(pos.xy, pos.zw);
        }}"
    );
    let (faults, written) = faults_of("filter", &helper);
    assert_eq!(written, 8);
    assert!(
        faults.iter().any(|f| f.contains("returns early (2 returns) and reads src as it is and through a sampler")),
        "{faults:#?}"
    );
    assert!(faults.iter().any(|f| f.contains("src is read in a helper")), "{faults:#?}");

    let parameter = format!(
        "{head}fn read(t: texture_2d<f32>, i: vec2<i32>) -> vec4<f32> {{ return textureLoad(t, i, 0); }}
        @fragment
        fn fs_read(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {{
            return read(src, vec2<i32>(pos.xy));
        }}"
    );
    let (faults, _) = faults_of("parameter", &parameter);
    assert!(faults.iter().any(|f| f.contains("comes through a function's parameter")), "{faults:#?}");

    // the same shape on an array of images (as the smudge passes' brush shapes) compiled on the
    // Mali in the builds before: not taken for it
    let array = "@group(0) @binding(0) var shapes: texture_2d_array<f32>;\n@group(0) @binding(1) var smp: sampler;\n\
        fn mask(uv: vec2<f32>, sharp: bool) -> f32 {
            if (sharp) {
                return textureLoad(shapes, vec2<i32>(uv * 64.0), 0, 0).r;
            }
            return textureSampleLevel(shapes, smp, uv, 0, 0.0).r;
        }
        @fragment
        fn fs_mask(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
            return vec4<f32>(mask(pos.xy / 64.0, pos.z > 0.5));
        }";
    let (faults, written) = faults_of("array", array);
    assert_eq!(written, 8);
    assert!(faults.is_empty(), "{faults:#?}");

    let straight = format!(
        "{head}@fragment
        fn fs_liquified(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {{
            let i = vec2<i32>(pos.xy);
            let offset = pos.zw;
            let moved = textureSampleLevel(src, smp, (pos.xy + offset) / 64.0, 0.0);
            return select(moved, textureLoad(src, i, 0), all(offset == vec2<f32>(0.0)));
        }}"
    );
    let (faults, written) = faults_of("filter", &straight);
    assert_eq!(written, 8);
    assert!(faults.is_empty(), "{faults:#?}");
}

/// The SPIR-V of an entry point, its functions' control flow and image instructions, for reading
/// by eye: `PROCRAFT_SPIRV_DUMP=<module>:<entry>` prints it (this test alone, `--nocapture`), of
/// the shader file `PROCRAFT_SPIRV_SOURCE` names if it is set; `PROCRAFT_SPIRV_OUT` names a file
/// to write the SPIR-V into.
#[test]
fn spirv_dump_when_asked() {
    let Ok(asked) = std::env::var("PROCRAFT_SPIRV_DUMP") else { return };
    let (label, entry) = asked.split_once(':').expect("<module>:<entry>");
    let source = match std::env::var("PROCRAFT_SPIRV_SOURCE") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => SHADERS.iter().find(|(l, _)| *l == label).map(|(_, s)| (*s).to_owned()).expect("no such module"),
    };
    let (module, info) = parsed(label, &source).unwrap();
    let ep = module.entry_points.iter().find(|e| e.name == entry).expect("no such entry point");
    let words = spirv_of(&module, &info, ep, (1, 6), true, true).unwrap();
    if let Ok(path) = std::env::var("PROCRAFT_SPIRV_OUT") {
        std::fs::write(path, words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
    }
    let spirv = Spirv::read(&words);
    let names = handle_names(&module);
    for inst in &spirv.insts {
        let shown = matches!(
            inst.op,
            OP_FUNCTION
                | OP_FUNCTION_PARAMETER
                | OP_FUNCTION_END
                | OP_FUNCTION_CALL
                | OP_SAMPLED_IMAGE
                | OP_LABEL
                | OP_RETURN
                | OP_RETURN_VALUE
                | OP_SELECT
                | OP_PHI
                | OP_SELECTION_MERGE
                | OP_BRANCH
                | OP_BRANCH_CONDITIONAL
        ) || (inst.op == OP_LOAD && inst.words.get(2).is_some_and(|p| spirv.handles.contains_key(p)))
            || takes_sampled(inst.op)
            || takes_image(inst.op);
        if shown {
            let words: Vec<String> = inst
                .words
                .iter()
                .map(|w| {
                    spirv.handles.get(w).and_then(|b| names.get(b)).map_or_else(|| spirv.name(*w), |n| format!("%{n}"))
                })
                .collect();
            println!("{:<28} {}", op_name(inst.op), words.join(" "));
        }
    }
    println!("{:#?}", shape_faults(&spirv, entry, &names, read_in_entry(label, entry)));
}
