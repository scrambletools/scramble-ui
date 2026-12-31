//! Tells screen readers what a window shows, and does what they ask.
use crate::core::keyboard::{self, key};
use crate::core::mouse;
use crate::core::{Event, Point, Size};

use accesskit::{
    Action, ActionHandler, ActionRequest, ActivationHandler,
    DeactivationHandler, Live, Node, NodeId, Rect, Role, Toggled, TreeId,
    TreeInfo, TreeUpdate,
};
use scramble_spoken::{self as spoken, Asked, Heard, Listener, Reveal, Said};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const ROOT: NodeId = NodeId(0);

type Wake = Arc<dyn Fn() + Send + Sync>;

/// What a reader's own threads share with the window.
struct Shared {
    listening: AtomicBool,
    asked: Mutex<Vec<Asked>>,
    fields: Mutex<Vec<u32>>,
    wake: Wake,
}

#[derive(Clone)]
struct Service(Arc<Shared>);

impl ActivationHandler for Service {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0.listening.store(true, Ordering::Relaxed);
        (self.0.wake)();
        None
    }
}

impl DeactivationHandler for Service {
    fn deactivate_accessibility(&mut self) {
        self.0.listening.store(false, Ordering::Relaxed);
    }
}

impl ActionHandler for Service {
    fn do_action(&mut self, request: ActionRequest) {
        let Some(id) = request
            .target_node
            .0
            .checked_sub(1)
            .and_then(|id| u32::try_from(id).ok())
        else {
            return;
        };

        let is_field = || {
            self.0
                .fields
                .lock()
                .expect("Lock text fields")
                .contains(&id)
        };

        let asked = match request.action {
            Action::Click => Asked::Press(id),
            Action::Increment => Asked::Raise(id),
            Action::Decrement => Asked::Lower(id),
            // Pressing a field is what puts the typing in it.
            Action::Focus if is_field() => Asked::Press(id),
            Action::Focus | Action::ScrollIntoView => Asked::Show(id),
            _ => return,
        };

        self.0.asked.lock().expect("Lock requests").push(asked);
        (self.0.wake)();
    }
}

/// What a window does next for a screen reader's user.
pub enum Step {
    /// Scroll this into sight.
    Reveal(Reveal),
    /// Do this here, as if with the pointer or the keyboard.
    Act(Point, Vec<Event>),
}

pub struct Reader {
    adapter: platform::Adapter,
    shared: Arc<Shared>,
    heard: Heard,
    next_id: u32,
    /// What waits for its control to be scrolled into sight.
    waiting: Option<Asked>,
    /// Whether everything is still where it was last told to be.
    is_current: bool,
}

impl Reader {
    /// Starts a reader for a window that has not been shown yet.
    pub fn new(event_loop: &ActiveEventLoop, window: &Window, wake: Wake) -> Self {
        let shared = Arc::new(Shared {
            listening: AtomicBool::new(false),
            asked: Mutex::new(Vec::new()),
            fields: Mutex::new(Vec::new()),
            wake,
        });

        Self {
            adapter: platform::adapter(
                event_loop,
                window,
                Service(shared.clone()),
            ),
            shared,
            heard: Heard::default(),
            next_id: 0,
            waiting: None,
            is_current: false,
        }
    }

    pub fn is_listening(&self) -> bool {
        self.shared.listening.load(Ordering::Relaxed)
    }

    pub fn process_event(&mut self, window: &Window, event: &WindowEvent) {
        platform::process_event(&mut self.adapter, window, event);
    }

    #[cfg(target_os = "android")]
    pub fn follow(&mut self) {
        self.adapter.follow();
    }

    /// Tells of what the window shows now.
    pub fn tell(
        &mut self,
        title: String,
        listener: Listener,
        screen: Size,
        scale_factor: f32,
    ) {
        let mut now = listener.finish();
        now.recognize(&self.heard.said, &mut self.next_id);
        self.heard = now;
        self.is_current = true;

        *self.shared.fields.lock().expect("Lock text fields") = self
            .heard
            .said
            .iter()
            .filter(|said| said.role.is_field())
            .map(|said| said.id)
            .collect();

        let heard = &self.heard;
        self.adapter
            .update_if_active(|| tree(title, heard, screen, scale_factor));
    }

    /// The next thing to do of what was asked, if any.
    pub fn next_step(&mut self, screen: Size) -> Option<Step> {
        if !self.is_current {
            return None;
        }

        if let Some(asked) = self.waiting.take() {
            let middle = self.heard.middle(asked.of(), screen)?;

            return Some(Step::Act(middle, events(asked, middle)));
        }

        loop {
            let asked = {
                let mut asked =
                    self.shared.asked.lock().expect("Lock requests");

                if asked.is_empty() {
                    return None;
                }

                asked.remove(0)
            };

            let is_shown = matches!(asked, Asked::Show(_));

            if let Some(reveal) = self.heard.reveal(asked.of()) {
                self.waiting = (!is_shown).then_some(asked);
                self.is_current = false;

                return Some(Step::Reveal(reveal));
            }

            if !is_shown
                && let Some(middle) = self.heard.middle(asked.of(), screen)
            {
                return Some(Step::Act(middle, events(asked, middle)));
            }
        }
    }

    pub fn is_asked(&self) -> bool {
        self.waiting.is_some()
            || !self.shared.asked.lock().expect("Lock requests").is_empty()
    }
}

impl fmt::Debug for Reader {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Reader")
            .field("listening", &self.is_listening())
            .finish_non_exhaustive()
    }
}

/// What does as asked with the control under a point.
fn events(asked: Asked, at: Point) -> Vec<Event> {
    let mut events =
        vec![Event::Mouse(mouse::Event::CursorMoved { position: at })];

    let arrow = match asked {
        Asked::Raise(_) => Some((
            key::Named::ArrowUp,
            keyboard::key::Code::ArrowUp,
        )),
        Asked::Lower(_) => Some((
            key::Named::ArrowDown,
            keyboard::key::Code::ArrowDown,
        )),
        _ => None,
    };

    if let Some((named, code)) = arrow {
        let key = keyboard::Key::Named(named);
        let physical_key = key::Physical::Code(code);
        let modifiers = keyboard::Modifiers::empty();
        let location = keyboard::Location::Standard;

        events.push(Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key.clone(),
            physical_key,
            location,
            modifiers,
            text: None,
            repeat: false,
        }));
        events.push(Event::Keyboard(keyboard::Event::KeyReleased {
            key: key.clone(),
            modified_key: key,
            physical_key,
            location,
            modifiers,
        }));
    } else {
        events.extend(
            [
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ]
            .map(Event::Mouse),
        );
    }

    events
}

fn id_of(said: &Said) -> NodeId {
    NodeId(u64::from(said.id) + 1)
}

fn tree(
    title: String,
    heard: &Heard,
    screen: Size,
    scale_factor: f32,
) -> TreeUpdate {
    let mut root = Node::new(Role::Window);
    root.set_label(title);
    root.set_children(heard.said.iter().map(id_of).collect::<Vec<_>>());

    let focus = heard
        .said
        .iter()
        .find(|said| said.focused)
        .map_or(ROOT, id_of);

    let nodes = heard.said.iter().enumerate().map(|(index, said)| {
        let bounds = heard.placed(index, screen) * scale_factor;

        (
            id_of(said),
            node(
                said,
                Rect {
                    x0: f64::from(bounds.x),
                    y0: f64::from(bounds.y),
                    x1: f64::from(bounds.x + bounds.width),
                    y1: f64::from(bounds.y + bounds.height),
                },
            ),
        )
    });

    TreeUpdate {
        nodes: std::iter::once((ROOT, root)).chain(nodes).collect(),
        tree: Some(TreeInfo::new(ROOT)),
        tree_id: TreeId::ROOT,
        focus,
    }
}

fn node(said: &Said, bounds: Rect) -> Node {
    use spoken::Role as Kind;

    let mut node = Node::new(match said.role {
        Kind::Heading => Role::Heading,
        Kind::Button => Role::Button,
        Kind::Field => Role::TextInput,
        Kind::Password => Role::PasswordInput,
        Kind::Editor => Role::MultilineTextInput,
        Kind::Alert => Role::Alert,
        Kind::Checkbox => Role::CheckBox,
        Kind::Switch => Role::Switch,
        Kind::Radio => Role::RadioButton,
        Kind::Tab => Role::Tab,
        Kind::Choice => Role::ComboBox,
        Kind::Item => Role::MenuItem,
        Kind::Slider => Role::Slider,
        Kind::Progress => Role::ProgressIndicator,
        Kind::Picture => Role::Image,
        _ => Role::Label,
    });

    if node.role() == Role::Label {
        // Plain text is its own value.
        node.set_value(said.label.as_str());
    } else {
        node.set_label(said.label.as_str());

        if said.role.is_field() || !said.value.is_empty() {
            node.set_value(said.value.as_str());
        }
    }

    if said.role == Kind::Alert {
        node.set_live(Live::Assertive);
    }

    node.set_bounds(bounds);

    if let Some(level) = said.level {
        node.set_numeric_value(level.at);
        node.set_min_numeric_value(level.from);
        node.set_max_numeric_value(level.to);
    }

    if let Some(open) = said.open {
        node.set_expanded(open);
    }

    if !said.enabled {
        node.set_disabled();
    } else if said.role == Kind::Slider {
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
    } else if said.role.is_pressed() {
        node.add_action(Action::Click);
        node.add_action(Action::Focus);
    }

    if let Some(selected) = said.selected {
        if matches!(said.role, Kind::Tab | Kind::Item) {
            node.set_selected(selected);
        } else {
            node.set_toggled(Toggled::from(selected));
        }
    }

    node.add_action(Action::ScrollIntoView);
    node
}

#[cfg(not(target_os = "android"))]
mod platform {
    use super::Service;

    pub use accesskit_winit::Adapter;
    use winit::event::WindowEvent;
    use winit::event_loop::ActiveEventLoop;
    use winit::window::Window;

    pub fn adapter(
        event_loop: &ActiveEventLoop,
        window: &Window,
        service: Service,
    ) -> Adapter {
        Adapter::with_direct_handlers(
            event_loop,
            window,
            service.clone(),
            service.clone(),
            service,
        )
    }

    pub fn process_event(
        adapter: &mut Adapter,
        window: &Window,
        event: &WindowEvent,
    ) {
        adapter.process_event(window, event);
    }
}

#[cfg(target_os = "android")]
mod platform {
    use super::Service;

    use accesskit::TreeUpdate;
    use accesskit_android::InjectingAdapter;
    use accesskit_android::jni::errors::Result;
    use accesskit_android::jni::objects::JObject;
    use accesskit_android::jni::refs::Weak;
    use accesskit_android::jni::{self, Env, JavaVM, jni_sig, jni_str};
    use winit::event::WindowEvent;
    use winit::event_loop::ActiveEventLoop;
    use winit::window::Window;

    /// Reads for the view of the activity that shows now.
    pub struct Adapter {
        reading: InjectingAdapter,
        view: Weak<JObject<'static>>,
        service: Service,
    }

    impl Adapter {
        fn new(service: Service) -> Self {
            with_view(|env, view| {
                Ok(Self {
                    reading: InjectingAdapter::new(
                        env,
                        view,
                        service.clone(),
                        service.clone(),
                    ),
                    view: env.new_weak_ref(view)?,
                    service,
                })
            })
        }

        /// Android can put a new activity in the place of the old one, with a view of its own.
        pub fn follow(&mut self) {
            let is_same = with_view(|env, view| {
                self.view
                    .upgrade_local(env)?
                    .map_or(Ok(false), |known| env.is_same_object(known, view))
            });

            if !is_same {
                *self = Self::new(self.service.clone());
            }
        }

        pub fn update_if_active(&mut self, update: impl FnOnce() -> TreeUpdate) {
            self.reading.update_if_active(update);
        }
    }

    // ANDROID: the surface fills the whole window, as its outermost view does.
    #[allow(unsafe_code)]
    fn with_view<T>(
        f: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> Result<T>,
    ) -> T {
        let app = crate::android::app();
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };

        vm.attach_current_thread(|env| -> Result<_> {
            let activity = unsafe {
                JObject::from_raw(env, app.activity_as_ptr().cast())
            };
            let window = env
                .call_method(
                    &activity,
                    jni_str!(jni = jni, "getWindow"),
                    jni_sig!(jni = jni, "()Landroid/view/Window;"),
                    &[],
                )?
                .l()?;
            let view = env
                .call_method(
                    &window,
                    jni_str!(jni = jni, "getDecorView"),
                    jni_sig!(jni = jni, "()Landroid/view/View;"),
                    &[],
                )?
                .l()?;

            f(env, &view)
        })
        .expect("Reach the window's view")
    }

    pub fn adapter(
        _event_loop: &ActiveEventLoop,
        _window: &Window,
        service: Service,
    ) -> Adapter {
        Adapter::new(service)
    }

    pub fn process_event(
        _adapter: &mut Adapter,
        _window: &Window,
        _event: &WindowEvent,
    ) {
    }
}
