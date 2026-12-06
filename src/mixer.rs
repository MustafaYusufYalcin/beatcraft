//! Mixer: Master + 125 inserts + Current, with bus routing, aux sends, an effect-slot rack
//! and an interactive 3-band biquad EQ curve for the selected track.

use crate::app::App;
use crate::glass;
use crate::model::*;
use crate::synth::{eq3_response_db, EQ_HIGH_HZ, EQ_LOW_HZ, EQ_MID_HZ};
use crate::widgets::{self, col};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind};

const STRIP_W: f32 = 50.0;

impl App {
    pub fn mixer_panel(&mut self, ctx: &egui::Context) {
        let gap = egui::Margin { left: 4, right: 8, top: 4, bottom: 8 };
        egui::TopBottomPanel::bottom("mixer")
            .resizable(true)
            .default_height(306.0)
            .min_height(240.0)
            .frame(glass::panel_frame(ctx, col::panel(), egui::Margin::same(0), gap))
            .show(ctx, |ui| {
                glass::panel_surface(ui, egui::Margin::same(0), gap, f32::from(glass::ISLAND_RADIUS), true);
                widgets::panel_header(ui, &format!("  MIXER  ·  Master + {MIXER_INSERTS} inserts  ·  selected: {}", self.project.mixer[self.selected_insert].name));
                ui.horizontal_top(|ui| {
                    let fx_w = 324.0;
                    let strips_w = (ui.available_width() - fx_w - 8.0).max(200.0);
                    ui.allocate_ui(vec2(strips_w, ui.available_height()), |ui| {
                        egui::ScrollArea::horizontal().id_salt("mix_scroll").auto_shrink([false, false]).show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for i in 0..MIXER_TRACKS {
                                    self.strip(ui, i);
                                    if i == 0 {
                                        ui.add_space(6.0);
                                    }
                                }
                            });
                        });
                    });
                    ui.separator();
                    self.fx_rack(ui);
                });
            });
    }

    fn strip(&mut self, ui: &mut egui::Ui, i: usize) {
        let h = ui.available_height() - 4.0;
        let master = i == 0;
        let w = if master { STRIP_W + 14.0 } else { STRIP_W };
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        let sel = self.selected_insert == i;
        // channels routed here
        let routed: Vec<Color32> = self.project.channels.iter().filter(|c| c.insert == i).map(|c| widgets::rgb(c.color)).collect();
        let p = ui.painter().clone();
        p.rect_filled(
            rect,
            3.0,
            if sel {
                col::panel_hi()
            } else if master {
                Color32::from_rgb(0x3b, 0x45, 0x4c)
            } else {
                col::dark()
            },
        );
        if sel {
            p.rect_stroke(rect, 3.0, Stroke::new(1.0_f32, col::ACCENT), StrokeKind::Inside);
        }
        if resp.clicked() {
            self.selected_insert = i;
        }
        let any_solo = self.project.mixer.iter().skip(1).any(|m| m.solo);
        let ins = &mut self.project.mixer[i];
        // number + name
        let label = if master {
            "M".to_string()
        } else if i == MIXER_TRACKS - 1 {
            "C".to_string()
        } else {
            i.to_string()
        };
        p.text(pos2(rect.center().x, rect.top() + 8.0), Align2::CENTER_CENTER, label, FontId::monospace(10.0), col::dim());
        let name_r = Rect::from_min_size(pos2(rect.left() + 2.0, rect.top() + 15.0), vec2(rect.width() - 4.0, 14.0));
        p.with_clip_rect(name_r).text(
            name_r.center(),
            Align2::CENTER_CENTER,
            &ins.name,
            FontId::proportional(10.0),
            if routed.is_empty() && !master { col::dim() } else { col::text() },
        );
        // routing colours
        for (k, c) in routed.iter().take(4).enumerate() {
            p.rect_filled(Rect::from_min_size(pos2(rect.left() + 4.0 + k as f32 * 6.0, rect.top() + 31.0), vec2(5.0, 3.0)), 0.0, *c);
        }
        // active fx count / bus routing badge
        let nfx = ins.slots.iter().enumerate().filter(|(s, f)| f.is_some() && ins.slot_enabled.get(*s).copied().unwrap_or(true)).count();
        if ins.route_to > 0 {
            p.text(pos2(rect.right() - 3.0, rect.top() + 33.0), Align2::RIGHT_CENTER, format!("b{}", ins.route_to), FontId::proportional(8.0), col::GREEN);
        } else if nfx > 0 {
            p.text(pos2(rect.right() - 4.0, rect.top() + 33.0), Align2::RIGHT_CENTER, format!("fx{nfx}"), FontId::proportional(8.0), col::ACCENT);
        }
        // pan knob
        let knob_rect = Rect::from_center_size(pos2(rect.center().x, rect.top() + 50.0), vec2(22.0, 22.0));
        let mut kui = ui.new_child(egui::UiBuilder::new().max_rect(knob_rect));
        if widgets::knob(&mut kui, &mut ins.pan, -1.0, 1.0, 0.0, 22.0, col::ACCENT, "Pan") {
            self.dirty = true;
        }
        // fader + meter with peak hold
        let top = rect.top() + 66.0;
        let bottom = rect.bottom() - 26.0;
        let fr = Rect::from_min_max(pos2(rect.left() + 3.0, top), pos2(rect.left() + 3.0 + 20.0, bottom));
        let (changed, fresp) = widgets::fader_r(ui, &mut ins.volume, FADER_UNITY, fr);
        if changed {
            self.dirty = true;
        }
        crate::playlist::automation_menu(&fresp, AutomationTarget::MixerVolume(i), &mut self.auto_create);
        let mr = Rect::from_min_max(pos2(fr.right() + 4.0, top + 4.0), pos2(rect.right() - 5.0, bottom - 4.0));
        widgets::meter_with_hold(ui, mr, self.meters.get(i).copied().unwrap_or([0.0; 2]), self.peak_hold.get(i).copied().unwrap_or([0.0; 2]));
        // mute / solo
        let mbr = Rect::from_min_size(pos2(rect.left() + 3.0, rect.bottom() - 22.0), vec2(w / 2.0 - 4.0, 18.0));
        let sbr = Rect::from_min_size(pos2(rect.center().x + 1.0, rect.bottom() - 22.0), vec2(w / 2.0 - 4.0, 18.0));
        let mresp = ui.interact(mbr, ui.id().with(("mute", i)), Sense::click());
        let sresp = ui.interact(sbr, ui.id().with(("solo", i)), Sense::click());
        let audible = !ins.mute && (master || !any_solo || ins.solo);
        p.rect_filled(mbr, 2.0, if audible { widgets::shade(col::GREEN, 0.6) } else { col::darker() });
        p.text(mbr.center(), Align2::CENTER_CENTER, "ON", FontId::proportional(9.0), if audible { Color32::WHITE } else { col::dim() });
        p.rect_filled(sbr, 2.0, if ins.solo { widgets::shade(col::ACCENT, 0.7) } else { col::darker() });
        p.text(sbr.center(), Align2::CENTER_CENTER, "S", FontId::proportional(9.0), if ins.solo { Color32::WHITE } else { col::dim() });
        let mresp = mresp.on_hover_text("Click: mute / unmute · Right-click: solo");
        if mresp.clicked() {
            ins.mute = !ins.mute;
            self.dirty = true;
        }
        if !master && (sresp.on_hover_text("Solo").clicked() || mresp.secondary_clicked()) {
            let was = self.project.mixer[i].solo;
            for m in self.project.mixer.iter_mut().skip(1) {
                m.solo = false;
            }
            if !was {
                self.project.mixer[i].solo = true;
                self.project.mixer[i].mute = false;
            }
            self.dirty = true;
        }
    }

    fn fx_rack(&mut self, ui: &mut egui::Ui) {
        let i = self.selected_insert;
        let is_insert = i > 0 && i <= MIXER_INSERTS;
        // Snapshot short names for bus/send dropdowns without borrowing `self.project.mixer` twice.
        let bus_labels: Vec<(usize, String)> =
            (1..=24usize).filter(|&b| b != i && !link_closes_loop(&self.project.mixer, i, b)).map(|b| (b, format!("{b}: {}", self.project.mixer[b].name))).collect();
        // Sidechain sources for the compressor: every other insert that would not close a loop.
        let sc_labels: Vec<(usize, String)> = if is_insert {
            (1..=MIXER_INSERTS).filter(|&b| sidechain_allowed(&self.project.mixer, i, b)).map(|b| (b, format!("{b}: {}", self.project.mixer[b].name))).collect()
        } else {
            Vec::new()
        };
        ui.vertical(|ui| {
            ui.set_width(312.0);
            ui.add_space(3.0);
            let ins = &mut self.project.mixer[i];
            if ins.slot_enabled.len() < FX_SLOTS {
                ins.slot_enabled.resize(FX_SLOTS, true);
            }
            if ins.slot_mix.len() < FX_SLOTS {
                ins.slot_mix.resize(FX_SLOTS, 1.0);
            }
            // Header row: track name + stereo separation + dB
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(RichText::new(if i == 0 { "MASTER".to_string() } else { format!("INS {i}") }).color(col::ACCENT).strong());
                if is_insert && ui.add(egui::TextEdit::singleline(&mut ins.name).desired_width(82.0)).changed() {
                    self.dirty = true;
                }
                let db = fader_db(ins.volume);
                let db_txt = if db.is_finite() { format!("{db:+.1}dB") } else { "-inf".into() };
                ui.label(RichText::new(db_txt).size(9.5).monospace().color(col::dim()));
                ui.add_space(4.0);
                ui.label(RichText::new("SEP").size(8.5).color(col::dim()));
                if widgets::knob(ui, &mut ins.stereo_sep, -1.0, 1.0, 0.0, 18.0, Color32::from_rgb(0x88, 0xb8, 0xe8), "Stereo separation (-100% mono / +100% wide)") {
                    self.dirty = true;
                }
                if widgets::flat_button(ui, "Ø", ins.invert, 18.0, 16.0, col::ACCENT).on_hover_text("Invert polarity").clicked() {
                    ins.invert = !ins.invert;
                    self.dirty = true;
                }
            });
            // Bus routing & parallel Aux Send row (inserts 1..=125)
            if is_insert {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new("OUT").size(8.5).color(col::dim()));
                    let out_txt = if ins.route_to == 0 { "Master".to_string() } else { format!("Ins {}", ins.route_to) };
                    egui::ComboBox::from_id_salt(("route_out", i)).width(66.0).selected_text(RichText::new(out_txt).size(10.0)).show_ui(ui, |ui| {
                        if ui.selectable_label(ins.route_to == 0, "Master").clicked() {
                            ins.route_to = 0;
                            self.dirty = true;
                        }
                        for (b, lbl) in &bus_labels {
                            if ui.selectable_label(ins.route_to == *b, lbl).clicked() {
                                ins.route_to = *b;
                                self.dirty = true;
                            }
                        }
                    });
                    ui.label(RichText::new("SEND").size(8.5).color(col::dim()));
                    let send_txt = ins.send_to.map(|s| format!("Ins {s}")).unwrap_or_else(|| "None".into());
                    egui::ComboBox::from_id_salt(("send_out", i)).width(62.0).selected_text(RichText::new(send_txt).size(10.0)).show_ui(ui, |ui| {
                        if ui.selectable_label(ins.send_to.is_none(), "None").clicked() {
                            ins.send_to = None;
                            self.dirty = true;
                        }
                        for (b, lbl) in &bus_labels {
                            if ui.selectable_label(ins.send_to == Some(*b), lbl).clicked() {
                                ins.send_to = Some(*b);
                                if ins.send_amount < 0.05 {
                                    ins.send_amount = 0.35;
                                }
                                self.dirty = true;
                            }
                        }
                    });
                    ui.add_enabled_ui(ins.send_to.is_some(), |ui| {
                        if widgets::knob(ui, &mut ins.send_amount, 0.0, 1.0, 0.35, 16.0, col::GREEN, "Aux send level") {
                            self.dirty = true;
                        }
                    });
                });
            }
            ui.add_space(2.0);
            // 10 effect slots
            let slots_h = if ins.fx_mix(FxKind::Eq).is_some() { 84.0 } else { 126.0 };
            egui::ScrollArea::vertical().id_salt("fxslots").max_height(slots_h).show(ui, |ui| {
                for s in 0..FX_SLOTS.min(ins.slots.len()) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let cur = ins.slots[s];
                        let enabled = ins.slot_enabled[s];
                        ui.label(RichText::new(format!("{:>2}", s + 1)).size(9.5).monospace().color(col::dim()));
                        let led_on = cur.is_some() && enabled;
                        if widgets::led(ui, led_on, col::GREEN, 12.0).on_hover_text(if cur.is_some() { "Enable / bypass slot" } else { "Empty slot" }).clicked() && cur.is_some() {
                            ins.slot_enabled[s] = !ins.slot_enabled[s];
                            self.dirty = true;
                        }
                        egui::ComboBox::from_id_salt(("slot", i, s))
                            .width(196.0)
                            .selected_text(RichText::new(cur.map(|f| f.label()).unwrap_or("(empty)")).size(11.0).color(if led_on { col::text() } else { col::dim() }))
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(cur.is_none(), "(empty)").clicked() {
                                    ins.slots[s] = None;
                                    self.dirty = true;
                                }
                                for f in FxKind::ALL {
                                    if ui.selectable_label(cur == Some(f), f.label()).clicked() {
                                        ins.slots[s] = Some(f);
                                        ins.slot_enabled[s] = true;
                                        self.dirty = true;
                                    }
                                }
                            });
                        ui.add_enabled_ui(cur.is_some(), |ui| {
                            if widgets::knob(ui, &mut ins.slot_mix[s], 0.0, 1.0, 1.0, 16.0, if led_on { col::ACCENT } else { col::dim() }, "Slot wet/dry mix") {
                                self.dirty = true;
                            }
                        });
                    });
                }
            });
            ui.add_space(3.0);
            let (hphs, hflg, hgate) = (ins.fx_mix(FxKind::Phaser).is_some(), ins.fx_mix(FxKind::Flanger).is_some(), ins.fx_mix(FxKind::Gate).is_some());
            let (heq, hf, hdrv, hchr, hd, hr, hcmp) = (
                ins.fx_mix(FxKind::Eq).is_some(),
                ins.fx_mix(FxKind::Filter).is_some(),
                ins.fx_mix(FxKind::Drive).is_some(),
                ins.fx_mix(FxKind::Chorus).is_some(),
                ins.fx_mix(FxKind::Delay).is_some(),
                ins.fx_mix(FxKind::Reverb).is_some(),
                ins.fx_mix(FxKind::Compressor).is_some(),
            );
            // Interactive 3-band Biquad EQ frequency-response graph when 3-band EQ is loaded
            if heq && eq_curve_widget(ui, &mut ins.eq_low, &mut ins.eq_mid, &mut ins.eq_high) {
                self.dirty = true;
            }
            // Extra mode selectors for Filter (LP/HP/BP + RES) and Delay (sync + FB) when loaded
            if hf || hd {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if hf {
                        for m in FilterMode::ALL {
                            if widgets::flat_button(ui, m.label(), ins.filter_mode == m, 24.0, 16.0, Color32::from_rgb(0x7a, 0xb8, 0xe8)).clicked() {
                                ins.filter_mode = m;
                                self.dirty = true;
                            }
                        }
                        if widgets::knob(ui, &mut ins.filter_reso, 0.0, 0.9, 0.12, 16.0, Color32::from_rgb(0x7a, 0xb8, 0xe8), "Filter resonance") {
                            self.dirty = true;
                        }
                    }
                    if hd {
                        ui.add_space(4.0);
                        for d in DelaySync::ALL {
                            if widgets::flat_button(ui, d.label(), ins.delay_sync == d, 28.0, 16.0, col::GREEN).clicked() {
                                ins.delay_sync = d;
                                self.dirty = true;
                            }
                        }
                        if widgets::knob(ui, &mut ins.delay_feedback, 0.0, 0.88, 0.45, 16.0, col::GREEN, "Delay feedback") {
                            self.dirty = true;
                        }
                    }
                });
            }
            // Core effect knobs strip
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let gate_tip = format!("Noise gate threshold: {:.0} dB (drag, double-click resets)", ins.gate_threshold_db);
                for (label, v, (lo, hi), def, on, c, tip) in [
                    ("CUT", &mut ins.lowpass, (0.0, 1.0), 1.0, hf, Color32::from_rgb(0x7a, 0xb8, 0xe8), "CUT".to_string()),
                    ("DRV", &mut ins.drive, (0.0, 1.0), 0.35, hdrv, col::RED, "DRV".to_string()),
                    ("CHR", &mut ins.chorus, (0.0, 1.0), 0.35, hchr, Color32::from_rgb(0x6c, 0xc8, 0xc4), "CHR".to_string()),
                    ("PHS", &mut ins.phaser, (0.0, 1.0), 0.5, hphs, Color32::from_rgb(0xe0, 0x9a, 0xc8), "Phaser amount".to_string()),
                    ("FLG", &mut ins.flanger, (0.0, 1.0), 0.5, hflg, Color32::from_rgb(0xe8, 0xc8, 0x6a), "Flanger amount".to_string()),
                    ("GATE", &mut ins.gate_threshold_db, (-80.0, 0.0), -40.0, hgate, Color32::from_rgb(0x9a, 0xd8, 0x8a), gate_tip),
                    ("DLY", &mut ins.delay, (0.0, 1.0), 0.0, hd, col::GREEN, "DLY".to_string()),
                    ("REV", &mut ins.reverb, (0.0, 1.0), 0.0, hr, Color32::from_rgb(0xb0, 0x8a, 0xe0), "REV".to_string()),
                ] {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add_enabled_ui(on, |ui| {
                            if widgets::knob(ui, v, lo, hi, def, 24.0, if on { c } else { col::dim() }, &tip) {
                                self.dirty = true;
                            }
                        });
                        ui.label(RichText::new(label).size(8.5).color(if on { col::text() } else { col::dim() }));
                    });
                }
            });
            // Compressor settings, live while the compressor is loaded in a slot
            let cmp = ins.compressor.get_or_insert_with(Compressor::default);
            let dflt = Compressor::default();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (label, v, (lo, hi), def, tip) in [
                    ("THR", &mut cmp.threshold_db, Compressor::THRESHOLD_DB, dflt.threshold_db, "Compressor threshold, dB"),
                    ("RAT", &mut cmp.ratio, Compressor::RATIO, dflt.ratio, "Compressor ratio"),
                    ("ATK", &mut cmp.attack_ms, Compressor::ATTACK_MS, dflt.attack_ms, "Compressor attack, ms"),
                    ("REL", &mut cmp.release_ms, Compressor::RELEASE_MS, dflt.release_ms, "Compressor release, ms"),
                    ("MKP", &mut cmp.makeup_db, Compressor::MAKEUP_DB, dflt.makeup_db, "Compressor makeup gain, dB"),
                ] {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add_enabled_ui(hcmp, |ui| {
                            let c = if hcmp { col::ACCENT } else { col::dim() };
                            if widgets::knob(ui, v, lo, hi, def, 16.0, c, &format!("{tip} (drag, double-click resets)")) {
                                self.dirty = true;
                            }
                        });
                        ui.label(RichText::new(label).size(8.0).color(if hcmp { col::text() } else { col::dim() }));
                    });
                }
                // Sidechain: which insert's output drives the compressor (inserts 1..=125 only)
                if is_insert {
                    ui.add_enabled_ui(hcmp, |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            let sc_txt = ins.comp_sidechain.map(|s| format!("Ins {s}")).unwrap_or_else(|| "Self".into());
                            egui::ComboBox::from_id_salt(("comp_sc", i))
                                .width(58.0)
                                .selected_text(RichText::new(sc_txt).size(10.0))
                                .show_ui(ui, |ui| {
                                    if ui.selectable_label(ins.comp_sidechain.is_none(), "Self (no sidechain)").clicked() {
                                        ins.comp_sidechain = None;
                                        self.dirty = true;
                                    }
                                    for (b, lbl) in &sc_labels {
                                        if ui.selectable_label(ins.comp_sidechain == Some(*b), lbl).clicked() {
                                            ins.comp_sidechain = Some(*b);
                                            self.dirty = true;
                                        }
                                    }
                                })
                                .response
                                .on_hover_text("Compressor sidechain: another insert whose level drives this compressor");
                            ui.label(RichText::new("SC").size(8.0).color(if hcmp { col::text() } else { col::dim() }));
                        });
                    });
                }
            });
            let _ = Rect::NOTHING;
        });
    }
}

/// Interactive logarithmic 20 Hz – 20 kHz EQ curve with draggable Low / Mid / High handles.
fn eq_curve_widget(ui: &mut egui::Ui, lo: &mut f32, mid: &mut f32, hi: &mut f32) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(304.0, 52.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 3.0, col::LCD);
    p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, col::GRID), StrokeKind::Inside);

    let log_min = 20.0f32.ln();
    let log_max = 20000.0f32.ln();
    let hz_to_x = |hz: f32| r.left() + ((hz.ln() - log_min) / (log_max - log_min)).clamp(0.0, 1.0) * r.width();
    let db_to_y = |db: f32| r.center().y - (db.clamp(-14.0, 14.0) / 14.0) * (r.height() * 0.44);

    // Subtle frequency & dB grid lines
    for f in [100.0f32, 1000.0, 10000.0] {
        let x = hz_to_x(f);
        p.line_segment([pos2(x, r.top() + 2.0), pos2(x, r.bottom() - 2.0)], Stroke::new(1.0_f32, Color32::from_rgb(0x1f, 0x29, 0x2d)));
    }
    p.line_segment([pos2(r.left() + 2.0, r.center().y), pos2(r.right() - 2.0, r.center().y)], Stroke::new(1.0_f32, Color32::from_rgb(0x28, 0x35, 0x3a)));

    // Plot exact RBJ 3-band biquad frequency response
    let sr = SAMPLE_RATE as f32;
    let steps = 64usize;
    let mut pts = Vec::with_capacity(steps + 1);
    for k in 0..=steps {
        let frac = k as f32 / steps as f32;
        let hz = (log_min + frac * (log_max - log_min)).exp();
        let db = eq3_response_db(*lo, *mid, *hi, hz, sr);
        pts.push(pos2(r.left() + frac * r.width(), db_to_y(db)));
    }
    p.add(egui::Shape::line(pts, Stroke::new(1.8_f32, col::ACCENT)));

    // Labels
    p.text(r.left_top() + vec2(4.0, 2.0), Align2::LEFT_TOP, "3-BAND EQ", FontId::proportional(8.0), col::dim());
    p.text(r.right_top() + vec2(-4.0, 2.0), Align2::RIGHT_TOP, format!("{:+.1} / {:+.1} / {:+.1} dB", *lo, *mid, *hi), FontId::monospace(8.0), col::LCD_TEXT);

    // Three directly draggable band handles (LO 120 Hz, MID 1 kHz, HI 5.5 kHz)
    let mut changed = false;
    let bands: [(&str, f32, &mut f32, Color32); 3] = [
        ("EQ Low (120 Hz)", EQ_LOW_HZ, lo, Color32::from_rgb(0xe8, 0x8a, 0x6a)),
        ("EQ Mid (1 kHz)", EQ_MID_HZ, mid, col::ACCENT),
        ("EQ High (5.5 kHz)", EQ_HIGH_HZ, hi, Color32::from_rgb(0x7a, 0xb8, 0xe8)),
    ];
    for (idx, (tip, hz, val, col_b)) in bands.into_iter().enumerate() {
        let cx = hz_to_x(hz);
        let cy = db_to_y(*val);
        let hr = Rect::from_center_size(pos2(cx, cy), vec2(14.0, 14.0));
        let hresp = ui.interact(hr, ui.id().with(("eq_handle", idx)), Sense::click_and_drag());
        if hresp.dragged() {
            let fine = if ui.input(|i| i.modifiers.shift) { 0.25 } else { 1.0 };
            *val = (*val - hresp.drag_delta().y * 0.45 * fine).clamp(-12.0, 12.0);
            changed = true;
        }
        if hresp.double_clicked() {
            *val = 0.0;
            changed = true;
        }
        let rad = if hresp.hovered() || hresp.dragged() { 5.0 } else { 4.0 };
        p.circle_filled(pos2(cx, db_to_y(*val)), rad, col_b);
        p.circle_stroke(pos2(cx, db_to_y(*val)), rad, Stroke::new(1.0_f32, Color32::WHITE));
        hresp.on_hover_text(format!("{tip}: {:+.1} dB (drag up/down, double-click resets)", *val));
    }
    changed
}
