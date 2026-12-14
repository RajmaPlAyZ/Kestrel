use crate::{Element, Message, palette};
use iced::{
    Fill, Length, Point, Rectangle, Renderer, Size, Theme,
    advanced::{
        Layout, Widget, image,
        image::Renderer as _,
        layout, mouse, renderer,
        widget::{Tree, tree},
    },
};
use std::{
    cell::Cell,
    sync::LazyLock,
    time::{Duration, Instant},
};

const HOVER_PERIOD: f32 = 5.6;
const HOVER_AMPLITUDE: f32 = 9.;

// Each streak has its own lane, timing, and length so the motion stays staggered.
const STREAKS: [(f32, f32, f32, f32); 9] = [
    (0.06, 0.12, 0.92, 0.29),
    (0.17, 0.58, 0.74, 0.22),
    (0.29, 0.85, 1.04, 0.38),
    (0.39, 0.31, 0.83, 0.25),
    (0.50, 0.71, 0.67, 0.31),
    (0.62, 0.48, 1.12, 0.34),
    (0.74, 0.03, 0.79, 0.27),
    (0.84, 0.90, 0.96, 0.32),
    (0.93, 0.51, 1.17, 0.19),
];

const STREAK_WIDTH: u32 = 128;
const STREAK_HEIGHT: u32 = 44;

static STREAK: LazyLock<image::Handle> = LazyLock::new(|| {
    let mut pixels = Vec::with_capacity((STREAK_WIDTH * STREAK_HEIGHT * 4) as usize);
    let [_, red, green, blue] = palette::ACCENT.to_be_bytes();
    for y in 0..STREAK_HEIGHT {
        for x in 0..STREAK_WIDTH {
            let tail = ((x as f32 - 6.) / (STREAK_WIDTH as f32 - 6.)).clamp(0., 1.);
            let brightness = (1. - tail).powi(2);
            let taper = 0.65 + brightness * 1.85;
            let line_y = 34. - 0.23 * x as f32;
            let coverage = (1. - (y as f32 - line_y).abs() / taper).max(0.);
            let nose = (x as f32 / 6.).min(1.);
            pixels.extend_from_slice(&[
                red,
                green,
                blue,
                (brightness * coverage * nose * 255.) as u8,
            ]);
        }
    }
    image::Handle::from_rgba(STREAK_WIDTH, STREAK_HEIGHT, pixels)
});

static ROBOT: LazyLock<image::Handle> = LazyLock::new(|| {
    image::Handle::from_bytes(include_bytes!("../assets/mascot/robot.png").as_slice())
});

#[derive(Default)]
pub(crate) struct Mascot {
    elapsed: Duration,
    previous_tick: Option<Instant>,
}

impl Mascot {
    pub(crate) fn advance(&mut self, now: Instant) {
        if let Some(previous) = self.previous_tick.replace(now)
            && let Some(delta) = now.checked_duration_since(previous)
            && delta < Duration::from_millis(400)
        {
            self.elapsed += delta;
        }
    }

    pub(super) fn streaks(&self) -> Element<'static, Message> {
        Element::new(Streaks {
            elapsed: self.elapsed.as_secs_f64(),
        })
    }

    pub(super) fn view(&self, height: f32) -> Element<'static, Message> {
        Element::new(Motion {
            height,
            elapsed: self.elapsed.as_secs_f64(),
        })
    }
}

struct Motion {
    height: f32,
    elapsed: f64,
}

impl Widget<Message, Theme, Renderer> for Motion {
    fn size(&self) -> Size<Length> {
        Size::new(self.height.into(), self.height.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(self.height, self.height, Size::ZERO))
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let Some(native) = renderer.measure_image(&ROBOT) else {
            return;
        };
        let scale = (bounds.width / native.width as f32)
            .min((bounds.height - 2. * HOVER_AMPLITUDE).max(0.) / native.height as f32);
        let size = Size::new(native.width as f32 * scale, native.height as f32 * scale);
        let phase = (self.elapsed / f64::from(HOVER_PERIOD)).fract() as f32;
        let offset = -HOVER_AMPLITUDE * (phase * std::f32::consts::TAU).sin();
        let origin = Point::new(
            bounds.center_x() - size.width / 2.,
            bounds.center_y() - size.height / 2. + offset,
        );
        renderer.draw_image(
            image::Image::new(ROBOT.clone()),
            Rectangle::new(origin, size),
            clip,
        );
    }
}

struct Streaks {
    elapsed: f64,
}

impl Widget<Message, Theme, Renderer> for Streaks {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Fill, Fill, Size::ZERO))
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let slope_scale = (1.5 * bounds.height / bounds.width).clamp(0.55, 1.);
        for (lane, delay, period, length) in STREAKS {
            let phase = self.elapsed / (f64::from(period) * 1.45) + f64::from(delay);
            for offset in [0., 0.5] {
                let progress = (phase + offset).fract() as f32;
                let width = (length * bounds.width).clamp(32., 122.);
                let x = bounds.x + bounds.width * (1. - progress) - width * progress;
                let y = bounds.y + bounds.height * (lane + 0.23 * (progress - 0.5));
                let trail = Rectangle::new(
                    Point::new(x, y),
                    Size::new(
                        width,
                        width * STREAK_HEIGHT as f32 / STREAK_WIDTH as f32 * slope_scale,
                    ),
                );
                let opacity = (progress * 8.).min((1. - progress) * 8.).min(1.) * 0.78;
                renderer.draw_image(
                    image::Image::new(STREAK.clone()).opacity(opacity),
                    trail,
                    clip,
                );
            }
        }
    }
}

pub(super) fn glow(pointer: Point) -> Element<'static, Message> {
    Element::new(CursorGlow { pointer })
}

struct CursorGlow {
    pointer: Point,
}

type GlowPosition = Cell<Point>;

static GLOW: LazyLock<image::Handle> = LazyLock::new(|| {
    const SIZE: u32 = 192;
    let [_, red, green, blue] = palette::ACTIVE.to_be_bytes();
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = 2. * x as f32 / (SIZE - 1) as f32 - 1.;
            let dy = 2. * y as f32 / (SIZE - 1) as f32 - 1.;
            let falloff = (1. - dx * dx - dy * dy).max(0.);
            pixels.extend_from_slice(&[red, green, blue, (falloff.powi(3) * 172.) as u8]);
        }
    }
    image::Handle::from_rgba(SIZE, SIZE, pixels)
});

impl Widget<Message, Theme, Renderer> for CursorGlow {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<GlowPosition>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(GlowPosition::new(Point::new(0.65, 0.40)))
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Fill, Fill, Size::ZERO))
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };

        // Interactive layers can hide the draw cursor, so use the app's mouse position.
        let last = tree.state.downcast_ref::<GlowPosition>();
        let point = glow_center(last, self.pointer, bounds);
        let radius = (bounds.width.min(bounds.height) * 0.67).clamp(225., 540.);
        let glow_bounds = Rectangle::new(
            Point::new(point.x - radius, point.y - radius),
            Size::new(2. * radius, 2. * radius),
        );
        renderer.draw_image(image::Image::new(GLOW.clone()), glow_bounds, clip);
    }
}

fn glow_center(last: &GlowPosition, pointer: Point, bounds: Rectangle) -> Point {
    if bounds.contains(pointer) {
        last.set(Point::new(
            (pointer.x - bounds.x) / bounds.width,
            (pointer.y - bounds.y) / bounds.height,
        ));
        return pointer;
    }
    let relative = last.get();
    Point::new(
        bounds.x + relative.x * bounds.width,
        bounds.y + relative.y * bounds.height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glow_stays_at_last_home_position_until_pointer_returns() {
        let bounds = Rectangle::new(Point::new(48., 32.), Size::new(800., 600.));
        let last = GlowPosition::new(Point::new(0.65, 0.40));
        let inside = Point::new(248., 332.);
        assert_eq!(glow_center(&last, inside, bounds), inside);
        assert_eq!(glow_center(&last, Point::new(24., 100.), bounds), inside);
        let returned = Point::new(648., 482.);
        assert_eq!(glow_center(&last, returned, bounds), returned);
    }
}
