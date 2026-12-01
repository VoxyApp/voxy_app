use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VoxyIcon {
    Search,
    Close,
    Check,
    Plus,
    Mic,
    MicOff,
    Camera,
    Screen,
    PhoneOff,
    Folder,
    File,
    Chat,
    Server,
    Settings,
    Pin,
    Play,
    Pause,
    Speaker,
    SpeakerMute,
    Upload,
    Warning,
    Trash,
    Reply,
    MoreDots,
    CursorArrow,
    Hand,
    RectShape,
    CircleShape,
    Palette,
    TreeBranch,
    ThumbUp,
    Flame,
    Heart,
    Rocket,
    SmilePlus,
    Bell,
    Phone,
}

pub(crate) fn paint_icon(painter: &Painter, rect: Rect, icon: VoxyIcon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    let stroke = Stroke::new((r * 0.19).max(1.3), color);

    match icon {
        VoxyIcon::Search => {
            let lens_c = c - Vec2::splat(r * 0.15);
            let lens_r = r * 0.48;
            painter.circle_stroke(lens_c, lens_r, stroke);
            painter.line_segment(
                [
                    lens_c + Vec2::splat(lens_r * 0.72),
                    c + Vec2::splat(r * 0.65),
                ],
                stroke,
            );
        }
        VoxyIcon::Close => {
            let d = r * 0.48;
            painter.line_segment([c - Vec2::new(d, d), c + Vec2::new(d, d)], stroke);
            painter.line_segment([c + Vec2::new(d, -d), c + Vec2::new(-d, d)], stroke);
        }
        VoxyIcon::Check => {
            let p1 = c + Vec2::new(-r * 0.52, r * 0.05);
            let p2 = c + Vec2::new(-r * 0.12, r * 0.45);
            let p3 = c + Vec2::new(r * 0.56, -r * 0.42);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
        }
        VoxyIcon::Plus => {
            let d = r * 0.52;
            painter.line_segment([c - Vec2::new(d, 0.0), c + Vec2::new(d, 0.0)], stroke);
            painter.line_segment([c - Vec2::new(0.0, d), c + Vec2::new(0.0, d)], stroke);
        }
        VoxyIcon::Mic => {
            let cap = Rect::from_center_size(c - Vec2::new(0.0, r * 0.12), Vec2::new(r * 0.56, r * 0.92));
            painter.rect_stroke(cap, CornerRadius::same((r * 0.28) as u8), stroke, egui::StrokeKind::Inside);
            painter.line_segment([c + Vec2::new(0.0, r * 0.36), c + Vec2::new(0.0, r * 0.68)], stroke);
            painter.line_segment([c + Vec2::new(-r * 0.34, r * 0.68), c + Vec2::new(r * 0.34, r * 0.68)], stroke);
        }
        VoxyIcon::MicOff => {
            paint_icon(painter, rect, VoxyIcon::Mic, color);
            let d = r * 0.62;
            painter.line_segment([c - Vec2::new(d, d), c + Vec2::new(d, d)], stroke);
        }
        VoxyIcon::Camera => {
            let body = Rect::from_center_size(c - Vec2::new(r * 0.14, 0.0), Vec2::new(r * 1.0, r * 0.72));
            painter.rect_stroke(body, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            let pts = vec![
                c + Vec2::new(r * 0.38, -r * 0.18),
                c + Vec2::new(r * 0.72, -r * 0.32),
                c + Vec2::new(r * 0.72, r * 0.32),
                c + Vec2::new(r * 0.38, r * 0.18),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        VoxyIcon::Screen => {
            let mon = Rect::from_center_size(c - Vec2::new(0.0, r * 0.12), Vec2::new(r * 1.35, r * 0.88));
            painter.rect_stroke(mon, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            painter.line_segment([c + Vec2::new(0.0, r * 0.34), c + Vec2::new(0.0, r * 0.62)], stroke);
            painter.line_segment([c + Vec2::new(-r * 0.38, r * 0.62), c + Vec2::new(r * 0.38, r * 0.62)], stroke);
        }
        VoxyIcon::PhoneOff => {
            painter.line_segment([c + Vec2::new(-r * 0.58, 0.0), c + Vec2::new(r * 0.58, 0.0)], stroke);
            painter.line_segment([c + Vec2::new(-r * 0.58, 0.0), c + Vec2::new(-r * 0.45, r * 0.28)], stroke);
            painter.line_segment([c + Vec2::new(r * 0.58, 0.0), c + Vec2::new(r * 0.45, r * 0.28)], stroke);
        }
        VoxyIcon::Folder => {
            let box_r = Rect::from_center_size(c + Vec2::new(0.0, r * 0.08), Vec2::new(r * 1.3, r * 0.88));
            painter.rect_stroke(box_r, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [box_r.left_top(), box_r.left_top() + Vec2::new(r * 0.52, -r * 0.2)],
                stroke,
            );
        }
        VoxyIcon::File => {
            let doc = Rect::from_center_size(c, Vec2::new(r * 0.96, r * 1.28));
            painter.rect_stroke(doc, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            painter.line_segment([c + Vec2::new(-r * 0.24, -r * 0.2), c + Vec2::new(r * 0.24, -r * 0.2)], stroke);
            painter.line_segment([c + Vec2::new(-r * 0.24, r * 0.14), c + Vec2::new(r * 0.16, r * 0.14)], stroke);
        }
        VoxyIcon::Chat => {
            let b = Rect::from_center_size(c - Vec2::new(0.0, r * 0.08), Vec2::new(r * 1.28, r * 0.92));
            painter.rect_stroke(b, CornerRadius::same(3), stroke, egui::StrokeKind::Inside);
            painter.line_segment([b.left_bottom() + Vec2::new(r * 0.25, 0.0), b.left_bottom() + Vec2::new(r * 0.1, r * 0.28)], stroke);
        }
        VoxyIcon::Server => {
            let top = Rect::from_center_size(c - Vec2::new(0.0, r * 0.34), Vec2::new(r * 1.28, r * 0.44));
            let bot = Rect::from_center_size(c + Vec2::new(0.0, r * 0.34), Vec2::new(r * 1.28, r * 0.44));
            painter.rect_stroke(top, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            painter.rect_stroke(bot, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            painter.circle_filled(top.left_center() + Vec2::new(r * 0.25, 0.0), 1.5, color);
            painter.circle_filled(bot.left_center() + Vec2::new(r * 0.25, 0.0), 1.5, color);
        }
        VoxyIcon::Settings => {
            painter.circle_stroke(c, r * 0.38, stroke);
            for i in 0..6 {
                let a = i as f32 * std::f32::consts::FRAC_PI_3;
                let dir = Vec2::new(a.cos(), a.sin());
                painter.line_segment([c + dir * (r * 0.45), c + dir * (r * 0.68)], stroke);
            }
        }
        VoxyIcon::Pin => {
            painter.circle_stroke(c - Vec2::new(0.0, r * 0.22), r * 0.32, stroke);
            painter.line_segment([c + Vec2::new(0.0, r * 0.1), c + Vec2::new(0.0, r * 0.66)], stroke);
        }
        VoxyIcon::Play => {
            let pts = vec![
                c + Vec2::new(-r * 0.32, -r * 0.48),
                c + Vec2::new(r * 0.52, 0.0),
                c + Vec2::new(-r * 0.32, r * 0.48),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        VoxyIcon::Pause => {
            let w = r * 0.24;
            let h = r * 0.9;
            painter.rect_filled(Rect::from_center_size(c - Vec2::new(r * 0.28, 0.0), Vec2::new(w, h)), CornerRadius::same(1), color);
            painter.rect_filled(Rect::from_center_size(c + Vec2::new(r * 0.28, 0.0), Vec2::new(w, h)), CornerRadius::same(1), color);
        }
        VoxyIcon::Speaker => {
            let box_r = Rect::from_center_size(c - Vec2::new(r * 0.32, 0.0), Vec2::new(r * 0.34, r * 0.5));
            painter.rect_filled(box_r, CornerRadius::same(1), color);
            let cone = vec![
                box_r.right_top(),
                c + Vec2::new(r * 0.16, -r * 0.5),
                c + Vec2::new(r * 0.16, r * 0.5),
                box_r.right_bottom(),
            ];
            painter.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));
            painter.line_segment([c + Vec2::new(r * 0.44, -r * 0.25), c + Vec2::new(r * 0.44, r * 0.25)], stroke);
        }
        VoxyIcon::SpeakerMute => {
            paint_icon(painter, rect, VoxyIcon::Speaker, color);
            let d = r * 0.6;
            painter.line_segment([c - Vec2::new(d, d), c + Vec2::new(d, d)], stroke);
        }
        VoxyIcon::Upload => {
            painter.line_segment([c + Vec2::new(0.0, r * 0.45), c - Vec2::new(0.0, r * 0.45)], stroke);
            painter.line_segment([c - Vec2::new(0.0, r * 0.45), c + Vec2::new(-r * 0.35, -r * 0.1)], stroke);
            painter.line_segment([c - Vec2::new(0.0, r * 0.45), c + Vec2::new(r * 0.35, -r * 0.1)], stroke);
            painter.line_segment([c + Vec2::new(-r * 0.5, r * 0.62), c + Vec2::new(r * 0.5, r * 0.62)], stroke);
        }
        VoxyIcon::Warning => {
            let pts = vec![
                c + Vec2::new(0.0, -r * 0.56),
                c + Vec2::new(r * 0.6, r * 0.52),
                c + Vec2::new(-r * 0.6, r * 0.52),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.line_segment([c + Vec2::new(0.0, -r * 0.16), c + Vec2::new(0.0, r * 0.16)], stroke);
            painter.circle_filled(c + Vec2::new(0.0, r * 0.34), 1.3, color);
        }
        VoxyIcon::Trash => {
            let b = Rect::from_center_size(c + Vec2::new(0.0, r * 0.12), Vec2::new(r * 0.84, r * 0.92));
            painter.rect_stroke(b, CornerRadius::same(1), stroke, egui::StrokeKind::Inside);
            painter.line_segment([c + Vec2::new(-r * 0.56, -r * 0.36), c + Vec2::new(r * 0.56, -r * 0.36)], stroke);
        }
        VoxyIcon::Reply => {
            painter.line_segment([c + Vec2::new(-r * 0.48, -r * 0.1), c + Vec2::new(r * 0.45, -r * 0.1)], stroke);
            painter.line_segment([c + Vec2::new(-r * 0.48, -r * 0.1), c + Vec2::new(-r * 0.15, -r * 0.42)], stroke);
            painter.line_segment([c + Vec2::new(-r * 0.48, -r * 0.1), c + Vec2::new(-r * 0.15, r * 0.22)], stroke);
        }
        VoxyIcon::MoreDots => {
            for dx in [-r * 0.42, 0.0, r * 0.42] {
                painter.circle_filled(c + Vec2::new(dx, 0.0), 1.6, color);
            }
        }
        VoxyIcon::CursorArrow => {
            let pts = vec![
                c + Vec2::new(-r * 0.35, -r * 0.5),
                c + Vec2::new(r * 0.45, r * 0.15),
                c + Vec2::new(0.0, r * 0.22),
                c + Vec2::new(-r * 0.22, r * 0.55),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        VoxyIcon::Hand => {
            let palm = Rect::from_center_size(c, Vec2::new(r * 0.85, r * 0.95));
            painter.rect_stroke(palm, CornerRadius::same(3), stroke, egui::StrokeKind::Inside);
        }
        VoxyIcon::RectShape => {
            let box_r = Rect::from_center_size(c, Vec2::splat(r * 1.15));
            painter.rect_stroke(box_r, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
        }
        VoxyIcon::CircleShape => {
            painter.circle_stroke(c, r * 0.56, stroke);
        }
        VoxyIcon::Palette => {
            painter.circle_stroke(c, r * 0.62, stroke);
            painter.circle_filled(c + Vec2::new(-r * 0.22, -r * 0.15), 1.6, color);
            painter.circle_filled(c + Vec2::new(r * 0.22, -r * 0.15), 1.6, color);
            painter.circle_filled(c + Vec2::new(0.0, r * 0.24), 1.6, color);
        }
        VoxyIcon::TreeBranch => {
            painter.circle_stroke(c + Vec2::new(-r * 0.3, -r * 0.35), 2.2, stroke);
            painter.circle_stroke(c + Vec2::new(-r * 0.3, r * 0.35), 2.2, stroke);
            painter.circle_stroke(c + Vec2::new(r * 0.32, 0.0), 2.2, stroke);
            painter.line_segment([c + Vec2::new(-r * 0.3, -r * 0.15), c + Vec2::new(-r * 0.3, r * 0.15)], stroke);
            painter.line_segment([c + Vec2::new(-r * 0.1, 0.0), c + Vec2::new(r * 0.15, 0.0)], stroke);
        }
        VoxyIcon::ThumbUp => {
            let palm = Rect::from_min_size(c + Vec2::new(-r * 0.25, -r * 0.1), Vec2::new(r * 0.72, r * 0.65));
            painter.rect_stroke(palm, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            let cuff = Rect::from_min_size(c + Vec2::new(-r * 0.58, -r * 0.05), Vec2::new(r * 0.25, r * 0.58));
            painter.rect_filled(cuff, CornerRadius::same(1), color);
            painter.line_segment([c + Vec2::new(-r * 0.05, -r * 0.1), c + Vec2::new(r * 0.1, -r * 0.55)], stroke);
        }
        VoxyIcon::Flame => {
            let pts = vec![
                c + Vec2::new(0.0, -r * 0.62),
                c + Vec2::new(r * 0.46, r * 0.05),
                c + Vec2::new(r * 0.28, r * 0.56),
                c + Vec2::new(-r * 0.28, r * 0.56),
                c + Vec2::new(-r * 0.46, r * 0.05),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        VoxyIcon::Heart => {
            let pts = vec![
                c + Vec2::new(0.0, r * 0.54),
                c + Vec2::new(-r * 0.54, -r * 0.08),
                c + Vec2::new(-r * 0.28, -r * 0.48),
                c + Vec2::new(0.0, -r * 0.2),
                c + Vec2::new(r * 0.28, -r * 0.48),
                c + Vec2::new(r * 0.54, -r * 0.08),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        VoxyIcon::Rocket => {
            let pts = vec![
                c + Vec2::new(r * 0.48, -r * 0.48),
                c + Vec2::new(r * 0.18, r * 0.24),
                c + Vec2::new(-r * 0.24, -r * 0.18),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.line_segment([c + Vec2::new(-r * 0.18, r * 0.18), c + Vec2::new(-r * 0.48, r * 0.48)], stroke);
        }
        VoxyIcon::SmilePlus => {
            painter.circle_stroke(c, r * 0.58, stroke);
            painter.circle_filled(c + Vec2::new(-r * 0.2, -r * 0.14), 1.3, color);
            painter.circle_filled(c + Vec2::new(r * 0.2, -r * 0.14), 1.3, color);
            painter.line_segment([c + Vec2::new(-r * 0.22, r * 0.18), c + Vec2::new(r * 0.22, r * 0.18)], stroke);
        }
        VoxyIcon::Bell => {
            let dome = Rect::from_center_size(c - Vec2::new(0.0, r * 0.08), Vec2::new(r * 0.86, r * 0.92));
            painter.rect_stroke(dome, CornerRadius::same((r * 0.35) as u8), stroke, egui::StrokeKind::Inside);
            painter.line_segment([c + Vec2::new(-r * 0.58, r * 0.38), c + Vec2::new(r * 0.58, r * 0.38)], stroke);
            painter.circle_filled(c + Vec2::new(0.0, r * 0.58), 1.5, color);
        }
        VoxyIcon::Phone => {
            let pts = vec![
                c + Vec2::new(-r * 0.45, -r * 0.45),
                c + Vec2::new(-r * 0.15, -r * 0.2),
                c + Vec2::new(-r * 0.25, 0.0),
                c + Vec2::new(0.0, r * 0.25),
                c + Vec2::new(r * 0.2, r * 0.15),
                c + Vec2::new(r * 0.45, r * 0.45),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
    }
}
