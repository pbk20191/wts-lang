//! The state of one compilation, and its steps in order.

use std::path::PathBuf;
use std::rc::Rc;

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, Function, MethodDefinition, Program, TSIndexSignature};
use oxc_span::Span;

use crate::constants::Constant;
use crate::construct::Building;
use crate::failure::Site;
use crate::files::{File, ModuleTable, load};
use crate::fx::{HashMap, HashSet};
use crate::generics::{Env, Template};
use crate::interfaces::{Interface, InterfaceId};
use crate::named::Named;
use crate::outside::{From, Memory};
use crate::source::{Res, Source};
use crate::strings::Strings;
use crate::types::{ClassId, ClassRef, Pack, Type, TypeTables};
use crate::variables::{Cells, find_cells};
use crate::views::{Slot, ViewLayout};

#[derive(Clone)]
pub struct Param<'a> {
    pub name: &'a str,
    pub ty: Type,
    /// Its name in the text.
    pub at: Span,
    /// `b: i32 = 4`: what a call that leaves it out gives, a constant or null.
    pub default: Option<&'a Expression<'a>>,
    pub named: Named,
}

#[derive(Clone)]
pub struct Field<'a> {
    pub name: &'a str,
    pub ty: Type,
    /// Kept in one or two bytes, and read as an i32.
    pub pack: Option<Pack>,
    pub init: Option<&'a Expression<'a>>,
    /// The class that declares it: its initializer is read with that class's types.
    pub owner: ClassId,
    /// An immutable field of the struct.
    pub readonly: bool,
    /// Never null, and the constructor sets it before the object is there: the struct is made with it (construct.rs, promote).
    pub strict: bool,
    pub at: Span,
    /// Of a view: where it is.
    pub slot: Option<Slot>,
}

#[derive(Clone)]
pub struct Method<'a> {
    /// `get:x` and `set:x` for a getter and a setter: methods that are called without being named so.
    pub name: &'a str,
    pub class: ClassRef,
    pub decl: &'a MethodDefinition<'a>,
    pub params: Rc<[Param<'a>]>,
    pub ret: Type,
    /// The class that has a method of this name first, going down from the root.
    pub intro: ClassId,
    /// On the introducing method: it says `@open` or `abstract`, so it is a slot of the table. Said by the declaration alone.
    pub is_virtual: bool,
    /// On the introducing method: it is a slot, or an interface asks for it, by this function type (`$method.N.t`).
    pub asked: Option<usize>,
    /// An override that gives `T` where the one above gives `T | null`: `T`, and `ret` is that of the one above (the two
    /// functions are of one type of Wasm). A call of this one by its own class is of `T`, with one test.
    pub said: Option<Type>,
}

impl Method<'_> {
    /// Only said, for those below to write.
    pub fn is_abstract(&self) -> bool {
        self.decl.r#type == oxc_ast::ast::MethodDefinitionType::TSAbstractMethodDefinition
    }

    pub fn wat_name(&self) -> String {
        cat!("$", self.class.name, ".", self.name)
    }
}

#[derive(Clone)]
pub struct Constructor<'a> {
    pub decl: &'a MethodDefinition<'a>,
    pub params: Rc<[Param<'a>]>,
}

pub struct Class<'a> {
    pub me: ClassRef,
    pub decl: &'a oxc_ast::ast::Class<'a>,
    pub env: Env<'a>,
    pub base: Option<ClassId>,
    /// Those it names itself.
    pub implements: Vec<InterfaceId>,
    /// Some class with the same root implements an interface: they extend `$interface`.
    pub is_reached: bool,
    /// It says `extends VObject` itself.
    pub under_base: bool,
    /// Not under VObject: a struct of its fields alone, with no table of methods (vobject.rs).
    pub plain: bool,
    pub fields: Vec<Field<'a>>,
    /// Those of the bases first.
    pub all_fields: Vec<Field<'a>>,
    pub methods: Vec<Method<'a>>,
    /// `[i: i32]: T`: `o[i]` is o.at(i) and o.set(i, v).
    pub index: Option<&'a TSIndexSignature<'a>>,
    /// `for..of` goes over it by `length` and `at(i)`.
    pub is_iterated: bool,
    /// Its values are addresses, not objects; and what the `[i: i32]` of one is.
    pub view: Option<ViewLayout<'a>>,
    pub element: Option<(Type, Slot)>,
    pub constructor: Option<Constructor<'a>>,
    /// The nearest class, itself or a base, that has a constructor.
    pub constructor_owner: Option<ClassId>,
    /// A constructor of it, or of a base, has a part that runs when the object is there.
    pub rest: bool,
    pub subclasses: Vec<ClassId>,
    /// An object of it may come from another module, or go there (shared.rs).
    pub shared: bool,
    /// The methods of its table, by name.
    pub slots: Vec<&'a str>,
    /// The class whose table type it has.
    pub table: ClassId,
}

pub struct FunctionDecl<'a> {
    pub name: Rc<str>,
    pub decl: &'a Function<'a>,
    pub env: Env<'a>,
    pub generic: bool,
    /// `declare function`: a function of another module.
    pub from: Option<From<'a>>,
    /// The copy of a generic method: the class of its `this`.
    pub this: Option<ClassRef>,
    /// By this name, when the file is one that was given.
    pub exported: Option<&'a str>,
    pub params: Rc<[Param<'a>]>,
    pub ret: Type,
}

#[derive(Clone)]
pub struct Global<'a> {
    pub name: Rc<str>,
    pub ty: Type,
    pub init: Option<&'a Expression<'a>>,
    pub span: Span,
    pub constant: bool,
}

/// An expression that is written: its code and its type.
pub struct Value {
    pub code: String,
    pub ty: Type,
}

#[derive(Clone)]
pub struct Local {
    pub wat: String,
    pub ty: Type,
    pub constant: bool,
    /// Nothing in the text assigns to it.
    pub fixed: bool,
    /// A closure takes it and it changes: the local holds a struct with the value.
    pub cell: bool,
}

#[derive(Clone)]
pub struct Capture {
    pub wat: String,
    /// Its Wasm type: that of the value, or of the cell.
    pub wasm: String,
    /// The local of the function around.
    pub from: String,
}

/// What `break` and `continue` may leave.
#[derive(Clone)]
pub struct Leave<'a> {
    pub on_break: String,
    /// None: no loop, but a `switch` or a block with a name.
    pub on_continue: Option<String>,
    /// `name: for (..)`
    pub label: Option<&'a str>,
    /// A block: only `break name` leaves it.
    pub by_name_only: bool,
    /// The variables that have no value yet where a `break` leaves it (sound.rs): of all of them.
    pub breaks: Option<crate::fx::HashSet<String>>,
}

/// `finally { .. }` of a try that what is written stands in.
#[derive(Clone, Copy)]
pub struct Final<'a> {
    pub body: &'a oxc_ast::ast::BlockStatement<'a>,
    /// How many of these were open around the try.
    pub leaves: usize,
    pub scopes: usize,
}

/// The function that is being written.
#[derive(Default, Clone)]
pub struct Frame<'a> {
    pub scopes: Vec<HashMap<&'a str, Local>>,
    /// The variables declared with no value and not yet given one, by their Wasm names (sound.rs).
    pub unset: HashSet<String>,
    /// What was known not to be null at the end of the scope that was closed last (nulls.rs).
    pub ended: HashSet<String>,
    /// Of the loop that was written last: what its breaks left without a value, and what the end of its body did.
    pub loop_out: (Option<HashSet<String>>, HashSet<String>),
    pub locals: Vec<String>,
    pub names: HashSet<String>,
    pub class: Option<ClassId>,
    pub ret: Option<Type>,
    pub leaves: Vec<Leave<'a>>,
    pub finals: Vec<Final<'a>>,
    /// The name that the loop which comes next has.
    pub label: Option<&'a str>,
    pub counter: usize,
    pub captures: Vec<Capture>,
    /// The class whose constructor it is.
    pub constructs: Option<ClassId>,
    /// In `$C.new`, until the struct is made.
    pub building: Option<Building<'a>>,
    /// Where the optional chains that are being written go when something is null.
    pub chains: Vec<String>,
    /// In the copy of a generic for a function it is given (callee.rs): the parameter, that function, and the locals that hold
    /// what the function takes from around it.
    pub callees: HashMap<&'a str, (Rc<crate::types::Callee>, Vec<String>)>,
    /// The variables of a type with `| null` that are known not to be null here, by their Wasm names: how many scopes were open
    /// where that became known (nulls.rs).
    pub there: HashMap<String, usize>,
    /// Its name in the text, `$f`; nothing for a closure.
    pub me: String,
    /// How many `try` stand around what is written now.
    pub tries: usize,
    /// Where the calls start that are the last thing the function does (module.rs, tail calls).
    pub last: HashSet<u32>,
    /// How many rows the view in a local has, where it was said: a constant, or a local with it (views.rs).
    pub counts: HashMap<String, String>,
}

pub struct Compiler<'a> {
    pub arena: &'a Allocator,
    pub src: Source<'a>,
    pub files: Vec<File<'a>>,
    pub export_all: bool,
    /// Every statement, and what may trap in one, says its place in the source.
    pub places: bool,
    pub types: TypeTables,
    pub classes: Vec<Class<'a>>,
    pub class_ids: HashMap<Rc<str>, ClassId>,
    pub interfaces: Vec<Interface<'a>>,
    pub interface_ids: HashMap<Rc<str>, InterfaceId>,
    /// The classes, a base before its subclasses.
    pub order: Vec<ClassId>,
    pub functions: Vec<FunctionDecl<'a>>,
    pub function_ids: HashMap<Rc<str>, usize>,
    pub globals: Vec<Global<'a>>,
    pub global_ids: HashMap<Rc<str>, usize>,
    /// The names of the enums, and all constants.
    pub enums: HashSet<Rc<str>>,
    pub constants: HashMap<Rc<str>, Constant<'a>>,
    pub memories: Vec<Memory<'a>>,
    /// The calls that an `await` stands before and that were not reached yet (jspi.rs).
    pub awaiting: Vec<Span>,
    /// The objects at the top that are written already (top.rs).
    pub full: HashSet<Rc<str>>,
    pub templates: HashMap<Rc<str>, Template<'a>>,
    pub aliases: crate::alias::Aliases<'a>,
    /// The types that were found for a generic, by the place of the call and the copy it stands in (infer.rs).
    pub inferred: HashMap<(u32, String), Vec<Option<Type>>>,
    /// What is wrong in the functions that were written so far.
    pub errors: Vec<String>,
    /// A function that failed is read again, each statement that is refused told and passed over (statements.rs, statement_kept).
    pub recovering: bool,
    /// In the function being read again: what a refused statement declared or assigned to.
    pub poisoned: HashSet<&'a str>,
    /// Where something was found wrong before anything was translated (sound.rs, fields.rs, enums.rs): what the translation finds
    /// wrong in the same function or method is not told, as it may be the same thing again.
    pub early: Vec<Span>,
    /// The names of declarations that were refused, and where those are: what names them later is not told (Compiler::declared).
    pub broken: HashSet<&'a str>,
    pub broken_at: Vec<Span>,
    /// Where the first declaration was refused, how many copies of classes were missing: those found after it are not asked for.
    pub missing_cap: Option<usize>,
    /// How many refusals were told before the translation began.
    pub told_before: usize,
    /// What the type parameters stand for here.
    pub env: Env<'a>,
    /// All copies of generics are found: no new one is made.
    pub sealed: bool,
    /// `T extends C` of copies made before the classes are linked: checked once they are (generics.rs).
    pub constraints: Vec<crate::generics::Constraint<'a>>,
    /// The classes are declared and linked: what implements what, what extends what, is known.
    pub linked: bool,
    /// The copies made for the check of generics (generics.rs, check_copies): in that reading only they are translated.
    pub check_names: crate::fx::HashSet<Rc<str>>,
    /// The calls through an interface that one function answers (interfaces.rs).
    pub asked_sites: Vec<crate::interfaces::AskedSite>,
    /// Copies of classes that an earlier reading needed, and those that this one does.
    pub copies: Vec<Missing>,
    pub missing: Vec<Missing>,
    /// The generic methods among the templates, by the name they have there: their class (none for a static one).
    pub methods_of: HashMap<Rc<str>, Option<ClassId>>,
    /// What the editor is told of: the type of each expression, by where it stands (hints.rs).
    pub hints: Option<HashMap<(u32, u32), Type>>,
    /// Where the hints are kept: the parts of the text of these files; all where there are none.
    pub hinted_spans: Vec<(u32, u32)>,
    pub depth: usize,
    pub cells: Rc<Cells>,
    /// What the first part of a constructor hands to the rest.
    pub splits: HashMap<ClassId, Vec<(&'a str, Local)>>,
    /// The function being written, after those around it when it is a closure.
    pub frames: Vec<Frame<'a>>,
    pub closures: Vec<String>,
    pub closure_types: Vec<String>,
    pub closure_names: Vec<String>,
    /// `wtsc closures`: each function type that is written, its signature, and whether `Closure<..>` is around it already.
    pub fn_spans: Vec<(Span, usize, bool)>,
    /// `wtsc closures`: what goes where (a function type to another, a type to the place it is written at), and what is a
    /// closure for certain. By the address of the signature, the place in the text, or the signature's number.
    pub fn_flows: std::cell::RefCell<Vec<(u64, u64)>>,
    pub fn_roots: HashSet<u64>,
    pub fn_keep: Vec<Rc<crate::types::Signature>>,
    /// Inside the types of a generic or an array, where a function type is told apart by its signature alone.
    pub type_depth: usize,
    /// The generic copies that are not written: every call has its own (callee.rs).
    /// The functions that say something to the optimiser, by their names in the text (tuning.rs).
    pub hinted: HashMap<String, String>,
    /// The value of a `const` that is being written: there `view<V>(p, count)` may say how many rows, and what it said.
    pub counted: Option<Span>,
    pub count: Option<String>,
    /// An index of a view is looked at somewhere: the globals that say which one it was are in the module.
    pub looks: bool,
    pub shapes: HashSet<usize>,
    /// The code for an argument that is a function given to such a copy, by the argument's place.
    pub callee_args: HashMap<u32, String>,
    /// The functions that have an object for where a Closure<..> is needed: made once, when the module starts.
    pub wrapped: HashSet<String>,
    /// The functions that are handed on as values: the type that each is written with (`$bare.N`, or one of another module).
    pub function_types: HashMap<Rc<str>, (String, Option<Rc<crate::types::OuterFn>>)>,
    pub strings: Strings,
    /// Where it stops with a code.
    pub sites: Vec<Site<'a>>,
    /// The module has the tag `$thrown`.
    pub throws: bool,
    /// The features whose `if ($wts.feature.x)` is around what is being written (features.rs).
    /// `wtsc vobject`: where `extends VObject` is missing, instead of refusing at the first.
    /// The types, functions and globals of other Wasm modules (foreign.rs).
    pub foreign: crate::foreign::Foreign<'a>,
    pub needs_base: Option<Vec<(u32, &'static str)>>,
    pub guards: Vec<&'static str>,
    pub segments: crate::segments::Segments<'a>,
    pub nulls: crate::nulls::Nulls,
    /// The value of the assignment whose place is being found (sound.rs: null to a field).
    pub assigned: Option<&'a oxc_ast::ast::Expression<'a>>,
    pub whens: crate::features::Whens,
    pub sound: Rc<crate::sound::Sound>,
    /// Functions and classes that are named only where the build does not go: not written (untaken.rs).
    pub unwritten: HashSet<Rc<str>>,
    /// Tables, tags, memories of our own, globals of the border, several results (module.rs).
    pub module: crate::module::Module<'a>,
    /// A build by modules: what is this module's and what is another's (units.rs).
    pub units: Option<std::sync::Arc<crate::units::Units>>,
    /// The function that is written next is another module's: imported from that module, by that name.
    pub importing: Option<(String, String, bool)>,
    /// A build by modules: the interfaces whose tables are looked for among a class's (units.rs).
    pub finds: std::collections::BTreeSet<Rc<str>>,
}

/// The files' names, for the first line of what is made of them.
pub fn shown(entries: &[PathBuf]) -> String {
    entries.iter().map(|f| f.file_name().unwrap_or_default().to_string_lossy()).collect::<Vec<_>>().join(", ")
}

/// The module and what is written beside it.
pub struct Made {
    pub wat: String,
    /// What each code it may stop with means.
    pub codes: String,
    /// The names of its classes.
    pub names: String,
    /// What the one who loads it has to know (meta.rs).
    pub meta: String,
}

pub fn compile(entries: &[PathBuf], modules: &ModuleTable, export_all: bool, places: bool) -> Res<Made> {
    compile_with(entries, modules, export_all, places, |_| {}, |_| {})
}

/// [compile], with [before] and [after] the module of each reading of the build itself is written (wtsc lsp-worker: the hints).
pub fn compile_with(entries: &[PathBuf], modules: &ModuleTable, export_all: bool, places: bool, mut before: impl FnMut(&mut Compiler), mut after: impl FnMut(&mut Compiler)) -> Res<Made> {
    let allocator = Allocator::default();
    let (loaded, texts) = crate::files::taking(|| Loaded::new(&allocator, entries, modules));
    let loaded = loaded?;
    let generics = std::cell::Cell::new(true);
    let told_all = tells_all();
    crate::setting::change(|s| s.tell_all = true);
    let mut build = || {
        #[cfg(test)]
        crate::setting::fault_at("build");
        with_loaded(&loaded, modules, export_all, |compiler| {
            compiler.places = places;
            before(compiler);
            let module = compiler.module(&shown(entries));
            after(compiler);
            generics.set(compiler.has_generics());
            let module = compiler.number_sites(module?);
            Ok(Made { wat: module, codes: compiler.table_of_codes(), names: compiler.table_of_names(), meta: compiler.meta()? })
        })
    };
    // also where the build failed: what else is wrong is told with it
    let mut told = Told::default();
    let made = match side_by_side() {
        None => {
            let made = build();
            if let Err(e) = &made {
                told.add(e, None);
            }
            check_unbuilt(&loaded, modules, export_all, generics.get(), &mut told);
            made
        }
        Some(threads) => {
            let apart = Apart::new(entries, modules, export_all, texts);
            std::thread::scope(|scope| {
                // where this thread stops at a fault, the others do too: the scope waits for them
                struct Stop<'s, 'e>(&'s Apart<'e>);
                impl Drop for Stop<'_, '_> {
                    fn drop(&mut self) {
                        if std::thread::panicking() {
                            self.0.stop(None);
                        }
                    }
                }
                let _stop = Stop(&apart);
                apart.start(scope, threads - 1);
                let made = build();
                if let Err(e) = &made {
                    told.add(e, None);
                }
                apart.built(generics.get(), crate::features::all_asked());
                apart.start(scope, threads - 1);
                // this thread takes its part of what is left
                apart.work();
                apart.go_on_with_fault();
                apart.tell(&mut told);
                made
            })
        }
    };
    crate::setting::change(|s| s.tell_all = told_all);
    told.result()?;
    made
}

/// A build (wtsc build, wtsc lsp-worker): a function that fails is read again for all that is wrong in it (Compiler::unit). The tools
/// that read a source for something else (wtsc nulls, closures, vobject ..) read it as before.
fn tells_all() -> bool {
    crate::setting::of(|s| s.tell_all)
}

thread_local! {
    /// The readings of [check_unbuilt] that make a copy of each generic for its check (generics.rs, check_copies).
    static CHECK_COPIES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A reading whose module is thrown away (compiler.rs, check_unbuilt): it stops once nothing can be wrong any more.
    static THROWN_AWAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// This thread reads for the check of generics.
pub fn checking_copies() -> bool {
    CHECK_COPIES.get()
}

/// The module of the reading of this thread is thrown away: only what is wrong in it is asked (emit.rs).
pub fn thrown_away() -> bool {
    THROWN_AWAY.get()
}

/// One reading of [check_unbuilt]: the check of generics, or the build with a feature or bool of `--define` the other way.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Unbuilt {
    Generics,
    Turned(String),
}

/// What the build does not translate is read all the same, and refused where it is wrong, as TypeScript reads it all: the body of
/// a generic, in a copy of its own whose types are what the parameters extend (`unknown` where they extend nothing); and the side
/// of a condition of the build (`$wts.feature.x`, `When<"define.NAME", T>`) that it does not take, in a reading with that feature or
/// bool the other way, one at a time. What these readings make is thrown away: the module is that of the build alone. What each finds
/// wrong is added to [told], where no other reading told of that place.
/// [generics]: the files have a generic that is not a method, which the reading for the check of generics makes a copy of (a
/// reading without one would read what the build did, as the build did).
pub fn check_unbuilt(loaded: &Loaded, modules: &ModuleTable, export_all: bool, generics: bool, told: &mut Told) {
    if generics {
        tell(told, &Unbuilt::Generics, &unbuilt(loaded, modules, export_all, &Unbuilt::Generics));
    }
    let mut done = std::collections::BTreeSet::new();
    while let Some(part) = crate::features::all_asked().into_iter().find(|p| !done.contains(p)) {
        done.insert(part.clone());
        if crate::features::turned(&part).is_some() {
            let job = Unbuilt::Turned(part);
            tell(told, &job, &unbuilt(loaded, modules, export_all, &job));
        }
    }
}

/// What the reading [job] found wrong, added to [told].
fn tell(told: &mut Told, job: &Unbuilt, done: &Res<()>) {
    let Err(e) = done else { return };
    match job {
        Unbuilt::Generics => told.add(e, None),
        Unbuilt::Turned(part) => {
            let how = crate::features::turned(part).map(|(_, _, how)| how).unwrap_or_default();
            told.add(e, Some(&cat!(" (with ", how, ": a side that this build does not take)")));
        }
    }
}

/// The reading [job] of [check_unbuilt], in this thread.
fn unbuilt(loaded: &Loaded, modules: &ModuleTable, export_all: bool, job: &Unbuilt) -> Res<()> {
    let read = || {
        THROWN_AWAY.set(true);
        let done = with_loaded(loaded, modules, export_all, |compiler| compiler.module("").map(|_| ()));
        THROWN_AWAY.set(false);
        done
    };
    match job {
        Unbuilt::Generics => {
            CHECK_COPIES.set(true);
            let copies = read();
            CHECK_COPIES.set(false);
            copies
        }
        Unbuilt::Turned(part) => {
            let Some((features, bools, _)) = crate::features::turned(part) else { return Ok(()) };
            crate::features::read_as(Some((features, bools)));
            let other = read();
            crate::features::read_as(None);
            other
        }
    }
}

/// The reading [job] of [check_unbuilt], with the files parsed anew (from the texts given to this thread), and what it asked about.
fn apart(entries: &[PathBuf], modules: &ModuleTable, export_all: bool, job: &Unbuilt) -> (Res<()>, Vec<String>) {
    crate::features::forget_asked();
    #[cfg(test)]
    crate::setting::fault_at("reading");
    let allocator = Allocator::default();
    let done = Loaded::new(&allocator, entries, modules).and_then(|loaded| unbuilt(&loaded, modules, export_all, job));
    let asked = crate::features::all_asked();
    crate::features::forget_asked();
    (done, asked)
}

/// The stack of a thread that builds: as deep as the main thread may go (8 MiB on Linux; Windows gives it 1), and more.
pub const STACK: usize = 16 << 20;

/// How many threads the readings of [check_unbuilt] may take, side by side; None: one, this one (one core, or a Wasm module, which
/// has no threads, or WTSC_THREADS=1).
fn side_by_side() -> Option<usize> {
    if cfg!(target_family = "wasm") {
        return None;
    }
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let said = crate::setting::of(|s| s.threads).or_else(|| crate::setting::environment("WTSC_THREADS").and_then(|t| t.parse::<usize>().ok()));
    let threads = said.filter(|&t| t > 0).unwrap_or(cores);
    (threads > 1).then_some(threads)
}

/// [check_unbuilt], with its readings in threads side by side, each with the files parsed anew from the texts the build read. They
/// start with the reading of the build itself, from what the texts show they will be (a generic of the top, `$wts.feature.x`,
/// `When<"define.NAME", T>`); what the build and each reading then asked about is read as well. What they find wrong is told as
/// [check_unbuilt] tells it: the same readings are made (and maybe more, which are not looked at), and what each found is added in
/// the order in which it makes them.
struct Apart<'e> {
    entries: &'e [PathBuf],
    modules: &'e ModuleTable,
    export_all: bool,
    texts: crate::files::Texts,
    state: std::sync::Mutex<Jobs>,
    changed: std::sync::Condvar,
}

#[derive(Default)]
struct Jobs {
    waiting: Vec<Unbuilt>,
    /// Every reading that was asked for: waiting, being read, read.
    known: std::collections::BTreeSet<Unbuilt>,
    running: usize,
    /// The threads that were started.
    threads: usize,
    /// The build itself is read: no job comes of it any more.
    built: bool,
    /// What each reading said, and what it asked about.
    made: std::collections::BTreeMap<Unbuilt, (Res<()>, Vec<String>)>,
    /// The build's own: whether it has a generic that is checked, and what it asked about.
    asked: Option<(bool, Vec<String>)>,
    /// A thread stopped at a fault of the compiler: the others stop too, and the fault goes on in the thread of the build.
    fault: Option<Box<dyn std::any::Any + Send>>,
    stopped: bool,
}

impl Jobs {
    fn add(&mut self, job: Unbuilt) {
        if let Unbuilt::Turned(part) = &job
            && crate::features::turned(part).is_none()
        {
            return;
        }
        if self.known.insert(job.clone()) {
            self.waiting.push(job);
        }
    }
}

impl<'e> Apart<'e> {
    fn new(entries: &'e [PathBuf], modules: &'e ModuleTable, export_all: bool, texts: crate::files::Texts) -> Apart<'e> {
        let mut jobs = Jobs::default();
        let (generics, parts) = foreseen(&texts);
        if generics {
            jobs.add(Unbuilt::Generics);
        }
        parts.into_iter().for_each(|p| jobs.add(Unbuilt::Turned(p)));
        Apart { entries, modules, export_all, texts, state: std::sync::Mutex::new(jobs), changed: std::sync::Condvar::new() }
    }

    /// Threads that read what is waiting, until all is read: as many as there are jobs waiting, and no more than [threads] in all.
    fn start<'s>(&'s self, scope: &'s std::thread::Scope<'s, '_>, threads: usize) {
        let more = {
            let mut jobs = self.lock();
            let more = threads.saturating_sub(jobs.threads).min(jobs.waiting.len());
            jobs.threads += more;
            more
        };
        for _ in 0..more {
            // one that cannot be made leaves its jobs to the others, and to this thread
            let setting = crate::setting::now();
            let _ = std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, || {
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::setting::within(setting, || self.work())));
                if let Err(fault) = done {
                    self.stop(Some(fault));
                }
            });
        }
    }

    /// Nobody waits for anybody any more: a thread stopped at a fault, which would else leave the others waiting for it.
    fn stop(&self, fault: Option<Box<dyn std::any::Any + Send>>) {
        let mut jobs = self.lock();
        jobs.stopped = true;
        if jobs.fault.is_none() {
            jobs.fault = fault;
        }
        self.changed.notify_all();
    }

    /// The fault that one of the threads stopped at goes on in this one.
    fn go_on_with_fault(&self) {
        let fault = self.lock().fault.take();
        if let Some(fault) = fault {
            std::panic::resume_unwind(fault);
        }
    }

    /// The build itself is read (or refused): the readings that it asks for are added.
    fn built(&self, generics: bool, asked: Vec<String>) {
        let mut jobs = self.lock();
        if generics {
            jobs.add(Unbuilt::Generics);
        }
        asked.iter().for_each(|p| jobs.add(Unbuilt::Turned(p.clone())));
        jobs.asked = Some((generics, asked));
        jobs.built = true;
        self.changed.notify_all();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Jobs> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Reads what is waiting until nothing is and nothing more can come.
    fn work(&self) {
        crate::files::read_from(Some(self.texts.clone()));
        let mut jobs = self.lock();
        loop {
            if jobs.stopped {
                break;
            }
            let Some(job) = jobs.waiting.pop() else {
                if jobs.built && jobs.running == 0 {
                    break;
                }
                jobs = self.changed.wait(jobs).unwrap_or_else(std::sync::PoisonError::into_inner);
                continue;
            };
            jobs.running += 1;
            drop(jobs);
            let read = apart(self.entries, self.modules, self.export_all, &job);
            jobs = self.lock();
            jobs.running -= 1;
            read.1.iter().for_each(|p| jobs.add(Unbuilt::Turned(p.clone())));
            jobs.made.insert(job, read);
            self.changed.notify_all();
        }
        drop(jobs);
        crate::files::read_from(None);
    }

    /// What [check_unbuilt] tells, from what was read: what each reading found wrong is added to [told] in its order there.
    fn tell(&self, told: &mut Told) {
        let jobs = self.lock();
        let Some((generics, asked)) = &jobs.asked else { return };
        let mut asked: std::collections::BTreeSet<String> = asked.iter().cloned().collect();
        // every reading that check_unbuilt makes was made
        if *generics && let Some((done, more)) = jobs.made.get(&Unbuilt::Generics) {
            tell(told, &Unbuilt::Generics, done);
            asked.extend(more.iter().cloned());
        }
        let mut done = std::collections::BTreeSet::new();
        while let Some(part) = asked.iter().find(|p| !done.contains(*p)).cloned() {
            done.insert(part.clone());
            let job = Unbuilt::Turned(part);
            if let Some((read, more)) = jobs.made.get(&job) {
                tell(told, &job, read);
                asked.extend(more.iter().cloned());
            }
        }
    }
}

/// The first [a] or [b] of [bytes] at [from] or after it: eight bytes at a time.
fn next_of(bytes: &[u8], mut from: usize, a: u8, b: u8) -> Option<usize> {
    const ONES: u64 = 0x0101_0101_0101_0101;
    const HIGH: u64 = 0x8080_8080_8080_8080;
    let has = |x: u64, c: u8| {
        let v = x ^ (ONES * u64::from(c));
        v.wrapping_sub(ONES) & !v & HIGH
    };
    while from + 8 <= bytes.len() {
        let x = u64::from_le_bytes(bytes[from..from + 8].try_into().expect("eight bytes"));
        let marks = has(x, a) | has(x, b);
        if marks != 0 {
            return Some(from + (marks.trailing_zeros() / 8) as usize);
        }
        from += 8;
    }
    bytes[from.min(bytes.len())..].iter().position(|&c| c == a || c == b).map(|n| from + n)
}

/// What the texts show of the readings of [check_unbuilt], before anything is read: whether some file has a generic of its top (a
/// class, function, interface or type with `<` after its name), and the features and bools that it may ask about. A guess: what is
/// guessed and not asked is read and not looked at, and what is asked and not guessed is read once it is.
fn foreseen(texts: &crate::files::Texts) -> (bool, std::collections::BTreeSet<String>) {
    let mut generics = false;
    let mut parts = std::collections::BTreeSet::new();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    for text in texts.values() {
        let bytes = text.as_bytes();
        let name = |from: usize| {
            let end = bytes[from..].iter().position(|&c| !(word(c) || c == b'-')).map_or(bytes.len(), |n| from + n);
            &text[from..end]
        };
        // one pass over the two marks that all of these have: `$wts.`, and `<`
        let mut at = 0;
        while let Some(found) = next_of(bytes, at, b'$', b'<') {
            at = found + 1;
            let at = found;
            let rest = &text[at..];
            if let Some(feature) = rest.strip_prefix("$wts.feature.") {
                parts.insert(name(at + rest.len() - feature.len()).to_string());
            } else if let Some(define) = rest.strip_prefix("$wts.define.") {
                parts.insert(cat!("define.", name(at + rest.len() - define.len())));
            } else if let Some(said) = rest.strip_prefix("<\"").filter(|_| text[..at].ends_with("When") || text[..at].ends_with("Unless")) {
                for part in said.split('"').next().unwrap_or_default().split('&') {
                    let part = part.trim().trim_start_matches('!');
                    parts.insert(part.strip_prefix("feature.").unwrap_or(part).to_string());
                }
            } else if !generics && bytes[at] == b'<' {
                // `class Name<`, `function name<`, `interface Name<`, `type Name<`
                let before = text[..at].trim_end();
                let named = before.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
                let keyword = |k: &&str| named.trim_end().strip_suffix(*k).is_some_and(|b| b.bytes().last().is_none_or(|c| !word(c)));
                generics = named.len() < before.len() && named.ends_with(char::is_whitespace) && ["class", "function", "interface", "type"].iter().any(keyword);
            }
        }
    }
    (generics, parts)
}

/// What the readings of one build found wrong, each place once, in the order they found it.
#[derive(Default)]
pub struct Told {
    said: Vec<String>,
    places: HashSet<String>,
    /// Those that were not shown, of a reading that found more than it shows (Compiler::all_told).
    hidden: usize,
}

impl Told {
    /// What a reading refused with: a refusal a line, a line without a place belonging to the one before it; [after] is put after
    /// each.
    pub fn add(&mut self, text: &str, after: Option<&str>) {
        let mut each: Vec<(Option<&str>, String)> = Vec::new();
        for line in text.lines() {
            if let Some(n) = line.strip_prefix("and ").and_then(|n| n.strip_suffix(" more")).and_then(|n| n.parse::<usize>().ok()) {
                self.hidden += n;
                continue;
            }
            match (place_of(line), each.last_mut()) {
                (None, Some(last)) => last.1 += &cat!("\n", line),
                (place, _) => each.push((place, line.to_string())),
            }
        }
        // a place that another reading told of is told once; one reading may tell of a place twice (two fields of a class)
        let mut here = HashSet::default();
        for (place, mut one) in each {
            if place.is_some_and(|p| self.places.contains(p)) || self.said.contains(&one) {
                continue;
            }
            here.extend(place.map(str::to_string));
            one += after.unwrap_or_default();
            self.said.push(one);
        }
        self.places.extend(here);
    }

    pub fn result(mut self) -> Res<()> {
        if self.said.is_empty() {
            return Ok(());
        }
        let more = self.said.len().saturating_sub(MOST) + self.hidden;
        self.said.truncate(MOST);
        let mut text = self.said.join("\n");
        if more > 0 {
            text += &format!("\nand {more} more");
        }
        Err(text)
    }
}

/// How many refusals are told at most: those after them are counted.
const MOST: usize = 20;

/// `file:line:col` of a refusal (source.rs), where it has one.
fn place_of(line: &str) -> Option<&str> {
    line.match_indices(": ").map(|(end, _)| &line[..end]).find(|place| {
        let mut parts = place.rsplitn(3, ':');
        let (column, row) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        parts.next().is_some() && !column.is_empty() && !row.is_empty() && column.bytes().chain(row.bytes()).all(|b| b.is_ascii_digit())
    })
}

/// Every file that goes into the module of [entries].
pub fn all_files(entries: &[PathBuf], modules: &ModuleTable) -> Res<Vec<PathBuf>> {
    Ok(load(&Allocator::default(), entries, modules)?.1.into_iter().map(|f| f.path).collect())
}

/// Every file that goes into the module of [entries], and what each imports (`wtsc files --graph`).
pub fn import_graph(entries: &[PathBuf], modules: &ModuleTable) -> Res<Vec<(PathBuf, Vec<PathBuf>)>> {
    Ok(crate::files::graph(&load(&Allocator::default(), entries, modules)?.1))
}

/// Reads the files up to their classes, the classes' tables and what the functions are; [then] makes something of them.
///
/// A copy of a generic class that is written nowhere and that an inference needs (`new Box(5)`) is noted, and all is read again with
/// it: classes are known before anything is translated. A copy that asks for another, and so on, stops at [DEEPEST].
pub fn with_classes<T>(entries: &[PathBuf], modules: &ModuleTable, export_all: bool, then: impl FnMut(&mut Compiler) -> Res<T>) -> Res<T> {
    let allocator = Allocator::default();
    with_loaded(&Loaded::new(&allocator, entries, modules)?, modules, export_all, then)
}

/// The files of a build, read and parsed once for all its readings, and what is read off their texts alone; each reading takes a copy
/// of the files whose names it joins itself.
pub struct Loaded<'a> {
    arena: &'a Allocator,
    places: Vec<(String, usize)>,
    text: &'a str,
    files: Vec<File<'a>>,
    sound: std::cell::OnceCell<Rc<crate::sound::Sound>>,
    fields: std::cell::OnceCell<Vec<(Span, String)>>,
    enums: std::cell::OnceCell<Vec<(Span, String)>>,
    cells: std::cell::OnceCell<Rc<Cells>>,
}

impl<'a> Loaded<'a> {
    pub fn new(arena: &'a Allocator, entries: &[PathBuf], modules: &ModuleTable) -> Res<Loaded<'a>> {
        let (src, files) = load(arena, entries, modules)?;
        Ok(Loaded { arena, places: src.files, text: src.text, files, sound: Default::default(), fields: Default::default(), enums: Default::default(), cells: Default::default() })
    }

    fn programs(&self) -> impl Iterator<Item = &'a Program<'a>> + Clone + '_ {
        self.files.iter().map(|f| f.program)
    }
}

/// [with_classes], of files that are read already.
pub fn with_loaded<'a, T>(loaded: &Loaded<'a>, modules: &ModuleTable, export_all: bool, mut then: impl FnMut(&mut Compiler) -> Res<T>) -> Res<T> {
    const DEEPEST: usize = 32;
    let mut copies: Vec<Missing> = Vec::new();
    loop {
        let (done, missing) = one_reading(loaded, modules, export_all, copies.clone(), &mut then);
        let before = copies.len();
        for one in missing {
            if !copies.iter().any(|c| c.name == one.name) {
                copies.push(one);
            }
        }
        let rounds = copies[..before].last().map_or(0, |c| c.round);
        if done.is_ok() || copies.len() == before || rounds >= DEEPEST {
            return done;
        }
        copies[before..].iter_mut().for_each(|c| c.round = rounds + 1);
    }
}

/// A copy of a class or an interface that is needed and was not made: the generic, and its types.
#[derive(Clone)]
pub struct Missing {
    pub base: Rc<str>,
    pub name: Rc<str>,
    pub types: Vec<Type>,
    /// In which reading it was met.
    pub round: usize,
}

fn one_reading<'a, T>(loaded: &Loaded<'a>, modules: &ModuleTable, export_all: bool, copies: Vec<Missing>, then: &mut impl FnMut(&mut Compiler) -> Res<T>) -> (Res<T>, Vec<Missing>) {
    let (allocator, src, files) = (loaded.arena, Source::new(loaded.places.clone(), loaded.text), loaded.files.clone());
    let foreign = match crate::foreign::Foreign::load() {
        Ok(foreign) => foreign,
        Err(e) => return (Err(e), Vec::new()),
    };
    let cells = loaded.cells.get_or_init(|| Rc::new(find_cells(loaded.programs()))).clone();
    let mut compiler = Compiler {
        arena: allocator,
        src,
        files,
        export_all,
        places: false,
        types: TypeTables::default(),
        classes: Vec::new(),
        class_ids: HashMap::default(),
        interfaces: Vec::new(),
        interface_ids: HashMap::default(),
        order: Vec::new(),
        functions: Vec::new(),
        function_ids: HashMap::default(),
        globals: Vec::new(),
        global_ids: HashMap::default(),
        enums: HashSet::default(),
        constants: HashMap::default(),
        memories: Vec::new(),
        full: HashSet::default(),
        awaiting: Vec::new(),
        templates: HashMap::default(),
        aliases: crate::alias::Aliases::default(),
        inferred: HashMap::default(),
        errors: Vec::new(),
        recovering: false,
        poisoned: HashSet::default(),
        early: Vec::new(),
        broken: HashSet::default(),
        broken_at: Vec::new(),
        missing_cap: None,
        told_before: 0,
        env: Env::default(),
        sealed: false,
        constraints: Vec::new(),
        linked: false,
        check_names: crate::fx::HashSet::default(),
        depth: 0,
        cells,
        splits: HashMap::default(),
        frames: Vec::new(),
        closures: Vec::new(),
        closure_types: Vec::new(),
        closure_names: Vec::new(),
        fn_spans: Vec::new(),
        fn_flows: Default::default(),
        fn_roots: HashSet::default(),
        fn_keep: Vec::new(),
        type_depth: 0,
        hinted: HashMap::default(),
        counted: None,
        count: None,
        looks: false,
        shapes: HashSet::default(),
        callee_args: HashMap::default(),
        wrapped: HashSet::default(),
        function_types: HashMap::default(),
        strings: Strings::default(),
        sites: Vec::new(),
        throws: false,
        foreign,
        needs_base: crate::setting::of(|s| s.collect_vobject).then(Vec::new),
        guards: Vec::new(),
        segments: crate::segments::Segments::default(),
        nulls: crate::nulls::Nulls::default(),
        assigned: None,
        whens: crate::features::Whens::default(),
        sound: Rc::default(),
        unwritten: HashSet::default(),
        asked_sites: Vec::new(),
        copies,
        missing: Vec::new(),
        methods_of: HashMap::default(),
        hints: None,
        hinted_spans: Vec::new(),
        module: crate::module::Module::default(),
        units: crate::units::current(),
        importing: None,
        finds: Default::default(),
    };
    let done = up_to_classes(&mut compiler, loaded, modules).and_then(|()| then(&mut compiler));
    // what was found wrong before anything was translated, where what was made of the classes did not tell it (a tool of its own)
    let done = match done {
        _ if compiler.errors.is_empty() => done,
        Ok(_) => compiler.all_told().and(done),
        Err(message) => Err(compiler.or_told(|_| Err(message)).err().unwrap_or_default()),
    };
    // after a declaration that is refused, the build is the same reading after reading: the copies are those asked for before it
    if let Some(cap) = compiler.missing_cap {
        compiler.missing.truncate(cap);
    }
    (done, compiler.missing)
}

/// Up to the classes. What the reading of the text alone finds wrong (sound.rs, fields.rs, enums.rs) is all told, each in its own
/// function, and the build goes on to find what else is; what is wrong with the declarations themselves stops it there.
fn up_to_classes(compiler: &mut Compiler, loaded: &Loaded, modules: &ModuleTable) -> Res<()> {
    compiler.sound = loaded.sound.get_or_init(|| Rc::new(crate::sound::scan(loaded.programs()))).clone();
    let sound = compiler.sound.clone();
    compiler.found_early(&sound.errors);
    // a declaration with the compiler's own name is not read on
    if sound.errors.iter().any(|e| e.1.ends_with(crate::sound::RESERVED)) {
        return compiler.all_told();
    }
    compiler.or_told(|c| c.name_all())?;
    compiler.or_told(|c| c.find_copies())?;
    compiler.or_told(|c| c.declare_all())?;
    // after the types of the fields, which say more of a field that is wrong
    compiler.found_early(loaded.fields.get_or_init(|| crate::fields::scan(loaded.programs())));
    compiler.found_early(loaded.enums.get_or_init(|| crate::enums::scan(loaded.programs())));
    compiler.or_told(|c| c.mark_wide())?;
    compiler.mark_plain();
    compiler.or_told(|c| c.check_supers())?;
    compiler.or_told(|c| c.mark_shared(&modules.2))?;
    compiler.or_told(|c| c.link_classes())?;
    compiler.or_told(|c| c.check_access_below())?;
    compiler.linked = true;
    for c in std::mem::take(&mut compiler.constraints) {
        // a copy whose type is refused for what its parameter extends: told, and the copy is read as made
        let done = compiler.check_constraint_now(&c);
        compiler.or_told(|compiler| compiler.declared(done, &[], c.at))?;
    }
    compiler.or_told(|c| c.check_foreign())?;
    compiler.mark_untaken();
    compiler.told_before = compiler.errors.len();
    Ok(())
}

impl<'a> Compiler<'a> {
    /// A generic of the top of a file, not a method: what the check of generics makes a copy of (generics.rs, check_copies).
    pub fn has_generics(&self) -> bool {
        self.templates.keys().any(|base| !self.methods_of.contains_key(base))
    }

    pub fn fail<T>(&self, at: Span, message: impl AsRef<str>) -> Res<T> {
        self.src.fail(at, message)
    }

    /// [code] with its place, when places are asked for.
    pub fn placed(&self, at: Span, code: String) -> String {
        if self.places && !code.is_empty() { self.src.mark(at) + &code } else { code }
    }

    /// What went well; else it is kept, and what is written next is written as if nothing had been.
    pub fn keep<T>(&mut self, done: Res<T>) -> Option<T> {
        match done {
            Ok(done) => Some(done),
            Err(message) => {
                if !self.errors.contains(&message) && !self.is_cascade(&message) {
                    self.errors.push(message);
                }
                self.reset();
                None
            }
        }
    }

    /// What is left of a function that failed: gone.
    fn reset(&mut self) {
        self.frames.clear();
        self.guards.clear();
        self.awaiting.clear();
        self.module.caught.clear();
    }

    /// One function, method or constructor whose declaration is at [at], read by [read]; what is wrong in it is kept, and None.
    /// Where it fails, it is read again with each statement that is refused told and passed over, so that all that is wrong in it is
    /// told at once, what was met first first. Where something was found wrong in it before anything was translated, it is read so
    /// from the start, and what its statements that have that in them are refused for is not told: it may be the same thing again.
    pub fn unit<T>(&mut self, at: Span, mut read: impl FnMut(&mut Self) -> Res<T>) -> Option<T> {
        if self.is_early(at) {
            let recovering = std::mem::replace(&mut self.recovering, true);
            let done = read(self);
            self.recovering = recovering;
            // where the function itself is refused (not one of its statements), what was found before stands for it
            return done.map_err(|_| self.reset()).ok();
        }
        let (mark, guards, awaiting, missing) = (self.errors.len(), self.guards.clone(), self.awaiting.clone(), self.missing.len());
        let first = match read(self) {
            // a copy of a class that was missing: the files are read again with it, and what is wrong is found then
            Err(first) if tells_all() && self.hints.is_none() && !self.recovering && self.missing.len() == missing && !self.is_twin(&first) => first,
            done => return self.keep(done),
        };
        // after a declaration that was refused, what reading again tells is all: what was met first may be that refusal again
        let forced = self.broken.is_empty();
        if forced {
            self.keep::<()>(Err(first.clone()));
        } else {
            self.reset();
        }
        (self.guards, self.awaiting, self.recovering) = (guards, awaiting, true);
        let again = read(self);
        self.recovering = false;
        // what reading again finds missing is not asked for: the copies, and so the module, are those of the build as it was
        self.missing.truncate(missing);
        self.keep(again);
        if forced {
            // what was met first stays first, also where reading again says it another way
            let more: Vec<_> = self.errors.drain(mark..).filter(|e| *e != first).collect();
            self.errors.push(first);
            self.errors.extend(more);
        }
        None
    }

    /// Something was found wrong in the text at [at] before anything was translated.
    pub fn is_early(&self, at: Span) -> bool {
        !self.early.is_empty() && at.end > at.start && self.early.iter().any(|e| at.start <= e.start && e.start < at.end)
    }

    /// A refusal of a declaration (a function, a member of a class, a statement of the top) in which something was found wrong before
    /// anything was translated: it may be the same thing again, said another way (`next: P = null`, and then the null of its value).
    fn is_twin(&self, refusal: &str) -> bool {
        if self.early.is_empty() {
            return false;
        }
        let Some(at) = self.src.offset_of(refusal).and_then(|at| self.declaration_of(at)) else { return false };
        self.early.iter().any(|e| at.start <= e.start && e.start < at.end)
    }

    /// A refusal that may be one told before, said again: in a declaration in which something was found wrong before anything was
    /// translated (is_twin), or in one that names a declaration that was refused.
    pub fn is_cascade(&self, refusal: &str) -> bool {
        if self.is_twin(refusal) {
            return true;
        }
        if self.broken.is_empty() {
            return false;
        }
        let Some(offset) = self.src.offset_of(refusal) else { return false };
        let Some(at) = self.declaration_of(offset) else { return false };
        // of a class as a whole (`B: n is a field of A already`): another refusal of it is no more than that
        let whole = self.is_class(at);
        self.broken_at.iter().any(|b| if whole { b.start <= offset && offset < b.end } else { b.start < at.end && at.start < b.end })
            || (!whole && self.src.text_of(at).split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).any(|word| self.broken.contains(word)))
    }

    /// [at] is the place of a class declaration of the top of a file.
    fn is_class(&self, at: Span) -> bool {
        self.classes.iter().any(|c| c.decl.span == at)
            || self.files.iter().flat_map(|f| f.program.body.iter()).any(|s| oxc_span::GetSpan::span(s) == at && matches!(crate::syntax::top(s), crate::syntax::Top::Class { .. }))
    }

    /// A declaration that is refused, of [names], at [at]: what is wrong is told, and the build goes on without it. What names it
    /// later is not told (statements.rs, statement_kept; is_cascade), as it may be no more than this refusal again. Err where the build
    /// stops here as before: a tool that reads the sources for something else, or a reading that found a copy of a class missing
    /// before (the files are read again with it, in the same order).
    pub fn declared(&mut self, done: Res<()>, names: &[&'a str], at: Span) -> Res<()> {
        let Err(message) = done else { return Ok(()) };
        if !tells_all() || (self.missing_cap.is_none() && !self.missing.is_empty()) {
            return Err(message);
        }
        self.missing_cap.get_or_insert(self.missing.len());
        if !self.errors.contains(&message) && !self.is_cascade(&message) {
            self.errors.push(message);
        }
        self.broken.extend(names.iter().copied());
        self.broken_at.push(at);
        Ok(())
    }

    /// The declaration that the place [at] is in: a member of a class, or a statement of the top of its file.
    fn declaration_of(&self, at: u32) -> Option<Span> {
        use oxc_ast::ast::{Declaration, ExportDefaultDeclarationKind, Statement};
        use oxc_span::GetSpan;
        let within = |s: Span| s.start <= at && at < s.end;
        let top = self.files.iter().flat_map(|f| f.program.body.iter()).find(|s| within(s.span()))?;
        let class = match top {
            Statement::ClassDeclaration(c) => Some(c),
            Statement::ExportDeclaration(e) => match &e.declaration {
                Declaration::ClassDeclaration(c) => Some(c),
                _ => None,
            },
            Statement::ExportDefaultDeclaration(e) => match &e.declaration {
                ExportDefaultDeclarationKind::ClassDeclaration(c) => Some(c),
                _ => None,
            },
            _ => None,
        };
        Some(class.and_then(|c| c.body.body.iter().map(|m| m.span()).find(|s| within(*s))).unwrap_or(top.span()))
    }

    /// What the reading of the text found wrong before anything is translated: told, and kept where it is (Compiler::unit).
    fn found_early(&mut self, found: &[(Span, String)]) {
        for (at, message) in found {
            // in a declaration that was refused: it may be that refusal again (a field whose type is refused, and has no value)
            if self.broken_at.iter().any(|b| b.start <= at.start && at.start < b.end) {
                continue;
            }
            let told = cat!(self.src.place(*at), ": ", message);
            if !self.errors.contains(&told) {
                self.errors.push(told);
                self.early.push(*at);
            }
        }
    }

    /// A step that stops the build where it fails: then what is wrong, with what was found before it.
    fn or_told(&mut self, step: impl FnOnce(&mut Self) -> Res<()>) -> Res<()> {
        match step(self) {
            Ok(()) => Ok(()),
            Err(message) if self.errors.is_empty() => Err(message),
            Err(message) => {
                if !self.errors.contains(&message) && !self.is_cascade(&message) {
                    self.errors.push(message);
                }
                self.all_told()
            }
        }
    }

    /// All that is wrong, one a line, in the order it was met.
    pub fn all_told(&mut self) -> Res<()> {
        if self.errors.is_empty() {
            return Ok(());
        }
        let more = self.errors.len().saturating_sub(MOST);
        self.errors.truncate(MOST);
        let mut text = std::mem::take(&mut self.errors).join("\n");
        if more > 0 {
            text += &format!("\nand {more} more");
        }
        Err(text)
    }

    pub fn is_subclass(&self, class: ClassId, of: ClassId) -> bool {
        self.bases(class).any(|c| c == of)
    }

    /// The class itself, its base, and so on.
    pub fn bases(&self, class: ClassId) -> impl Iterator<Item = ClassId> {
        std::iter::successors(Some(class), |&c| self.classes[c].base)
    }

    pub fn own_method(&self, class: ClassId, name: &str) -> Option<&Method<'a>> {
        self.classes[class].methods.iter().find(|m| m.name == name)
    }

    pub fn method(&self, class: ClassId, name: &str) -> Option<&Method<'a>> {
        self.bases(class).find_map(|c| self.own_method(c, name))
    }

    pub fn field(&self, class: ClassId, name: &str) -> Option<&Field<'a>> {
        self.classes[class].all_fields.iter().find(|f| f.name == name)
    }

    pub fn is_slot(&self, m: &Method<'a>) -> bool {
        self.own_method(m.intro, m.name).is_some_and(|i| i.is_virtual)
    }

    /// Whether a value of the type [from] goes where [to] is needed.
    pub fn fits(&self, to: &Type, from: &Type) -> bool {
        if crate::closures::collects() {
            crate::closures::flow(&mut self.fn_flows.borrow_mut(), to, from);
        }
        match (to, from) {
            (Type::Array(to), Type::Array(from)) if from.readonly && !to.readonly => false,
            (Type::Ref(to), Type::Ref(from)) => self.is_subclass(from.id, to.id),
            (Type::Interface(to), Type::Ref(from)) => self.implements(from.id, to.id),
            (Type::Interface(to), Type::Interface(from)) => self.is_interface_under(from.id, to.id),
            (Type::Thrown, Type::Ref(_) | Type::Interface(_) | Type::Array(_) | Type::Fn(_) | Type::I31) => true,
            // `wtsc nulls` reads sources that a build would refuse for other reasons (a bare function given as unknown)
            (Type::Thrown, Type::Bare(_)) if crate::nulls::collects() => true,
            (Type::Fn(to), Type::Bare(from)) if crate::nulls::collects() => self.fits(&Type::Bare(to.clone()), &Type::Bare(from.clone())),
            (to, Type::Null) if to.accepts_null() => true,
            (_, Type::Never) => true,
            // a function that takes null too, or never gives it, where one is needed that need not take it, or may give it:
            // only while a fixer reads. In a build the two are two types of Wasm (`(ref $T)`, `(ref null $T)`): written alike.
            (Type::Fn(to), Type::Fn(from)) | (Type::Bare(to), Type::Bare(from)) if crate::nulls::passes() => {
                to.params.len() == from.params.len()
                    && to.outer.as_ref().map(|o| &o.id) == from.outer.as_ref().map(|o| &o.id)
                    && to.params.iter().zip(&from.params).all(|(to, from)| to.sure().is_same(from.sure()) && (from.is_opt() || !to.is_opt()))
                    && to.ret.sure().is_same(from.ret.sure())
                    && (to.ret.is_opt() || !from.ret.is_opt())
            }
            (Type::Opt(to), Type::Opt(from)) => self.fits(to, from),
            (Type::Opt(to), from) => self.fits(to, from),
            // what may be null, where null is not taken: no (`wtsc nulls` reads on, and notes the place)
            (to, Type::Opt(from)) => (matches!(to, Type::Thrown) || crate::nulls::passes()) && self.fits(to, from),
            (Type::Maybe(a), b) | (b, Type::Maybe(a)) if !b.is_maybe() => a.is_same(b),
            _ => to.is_same(from),
        }
    }

    /// What a message that [from] does not go where [to] is needed adds, where the names of the two do not say it.
    pub fn why_not(to: &Type, from: &Type) -> String {
        match (to, from) {
            (Type::Interface(i), Type::Ref(c)) => cat!(": ", c.name, " does not say `implements ", i.name, "`"),
            (Type::Array(to), Type::Array(from)) if from.readonly && !to.readonly => ": the one given is readonly, the one needed is written".into(),
            _ => String::new(),
        }
    }

    pub fn check_fits(&mut self, at: Span, to: &Type, from: &Type) -> Res<()> {
        if from.is_opt() && !to.accepts_null() && self.fits(to, from.sure()) {
            return self.null_given(at, to, from);
        }
        if self.fits(to, from) {
            return Ok(());
        }
        let why = Self::why_not(to, from);
        let (from, to) = (self.types.show(from), self.types.show(to));
        self.fail(at, format!("{from} given where {to} is needed{why}"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn foreseen() {
        let texts = |t: &str| std::sync::Arc::new([(std::path::PathBuf::from("a.wts"), t.to_string())].into_iter().collect());
        let source = "class A { x: When<\"feature.threads&!define.TRACE\", i32> = 0; }\nif ($wts.feature.multiMemory && $wts.define.FAST) {}\n";
        let (generics, parts) = super::foreseen(&texts(&format!("{source}function f(a: i32): bool {{ return a < 3; }}")));
        assert!(!generics);
        assert_eq!(parts.into_iter().collect::<Vec<_>>(), ["define.FAST", "define.TRACE", "multiMemory", "threads"]);
        for generic in ["class List<T> {}", "export function largest <T>(a: T): T { return a; }", "interface Box<T> {}", "type Pair<A, B> = A;"] {
            assert!(super::foreseen(&texts(generic)).0, "{generic}");
        }
        for not in ["a.get<T>()", "const typed = x < y;", "subclass<T>", "let b = new List<i32>(0);"] {
            assert!(!super::foreseen(&texts(not)).0, "{not}");
        }
    }
}
