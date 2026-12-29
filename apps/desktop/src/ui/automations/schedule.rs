use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum FormPreset {
    Hourly,
    Daily,
    Weekdays,
    Weekly,
    Custom,
}

#[derive(Clone, PartialEq)]
pub(super) struct Schedule {
    preset: FormPreset,
    hour: String,
    minute: String,
    weekday: u8,
    cron: String,
    pub(super) timezone: String,
}

impl Schedule {
    pub(super) fn new(task: Option<&Automation>) -> Self {
        let cron = task.map_or("0 9 * * *", |a| a.cron.as_str());
        let (preset, hour, minute, weekday) = match classify_cron(cron) {
            Ok(SchedulePreset::Hourly { minute }) => (FormPreset::Hourly, 9, minute, 1),
            Ok(SchedulePreset::Daily { hour, minute }) => (FormPreset::Daily, hour, minute, 1),
            Ok(SchedulePreset::Weekdays { hour, minute }) => {
                (FormPreset::Weekdays, hour, minute, 1)
            }
            Ok(SchedulePreset::Weekly {
                weekday,
                hour,
                minute,
            }) => (FormPreset::Weekly, hour, minute, weekday),
            _ => (FormPreset::Custom, 9, 0, 1),
        };
        Self {
            preset,
            hour: format!("{hour:02}"),
            minute: format!("{minute:02}"),
            weekday,
            cron: cron.to_owned(),
            timezone: task.map_or_else(local_timezone, |a| a.timezone.clone()),
        }
    }

    pub(super) fn cron(&self) -> Result<String, String> {
        if self.preset == FormPreset::Custom {
            return Ok(self.cron.trim().to_owned());
        }
        let minute = self
            .minute
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|m| *m <= 59)
            .ok_or_else(|| tr("Minute is invalid.", "分钟无效。"))?;
        if self.preset == FormPreset::Hourly {
            return Ok(format!("{minute} * * * *"));
        }
        let hour = self
            .hour
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|h| *h <= 23)
            .ok_or_else(|| tr("Hour is invalid.", "小时无效。"))?;
        let days = match self.preset {
            FormPreset::Weekly => self.weekday.min(6).to_string(),
            FormPreset::Weekdays => "1-5".to_owned(),
            _ => "*".to_owned(),
        };
        Ok(format!("{minute} {hour} * * {days}"))
    }

    fn preview(&self) -> String {
        let Ok(cron) = self.cron() else {
            return tr("Enter a valid schedule.", "请输入有效的调度时间。");
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let Ok(next) = next_occurrence_ms(&cron, &self.timezone, now) else {
            return tr("Cron expression is invalid.", "Cron 表达式无效。");
        };
        format!(
            "{} · {} {}",
            describe_cron(&cron),
            tr("next run", "下次运行"),
            format_local_ms(next)
        )
    }
}

pub(super) fn schedule_picker(schedule: Signal<Schedule>) -> impl IntoElement {
    let picker = segmented_control(
        "Schedule",
        "调度",
        move || schedule.with(|s| s.preset),
        move |preset| {
            schedule.update(|s| {
                if s.preset == preset {
                    return;
                }
                if preset == FormPreset::Custom
                    && let Ok(cron) = s.cron()
                {
                    s.cron = cron;
                }
                s.preset = preset;
            });
        },
        [
            (
                FormPreset::Hourly,
                "automation-preset-hourly",
                "Hourly",
                "每小时",
            ),
            (
                FormPreset::Daily,
                "automation-preset-daily",
                "Daily",
                "每天",
            ),
            (
                FormPreset::Weekdays,
                "automation-preset-weekdays",
                "Weekdays",
                "工作日",
            ),
            (
                FormPreset::Weekly,
                "automation-preset-weekly",
                "Weekly",
                "每周",
            ),
            (
                FormPreset::Custom,
                "automation-preset-custom",
                "Custom",
                "自定义",
            ),
        ]
        .into_iter()
        .map(|(value, test_id, label_en, label_zh)| SegmentedOption {
            value,
            test_id,
            label_en,
            label_zh,
            icon: None,
        })
        .collect(),
    );
    // Keep every preset selectable at large text sizes as the dialog narrows.
    scroll().horizontal().w_full().child(
        view()
            .w_full()
            .min_w(move || px(480.0 * font_scale()))
            .child(picker),
    )
}

pub(super) fn schedule_controls(schedule: Signal<Schedule>) -> impl IntoElement {
    let preset = computed(move || schedule.with(|s| s.preset));
    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_3()
        .child(
            when(
                move || preset.get() == FormPreset::Custom,
                move || {
                    view()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap_3()
                        .flex_grow(1.0)
                        .basis(px(328.0))
                        .min_w(px(0.0))
                        .child(editor::label(|| tr("Cron expression", "Cron 表达式")))
                        .child(
                            editor::input("automation-cron", || {
                                tr("Cron expression", "Cron 表达式")
                            })
                            .flex_1()
                            .min_w(px(144.0))
                            .font_family("monospace")
                            .placeholder("0 9 * * *")
                            .value(move || schedule.with(|s| s.cron.clone()))
                            .on_change(move |value: &str| {
                                schedule.update(|s| s.cron = value.to_owned())
                            }),
                        )
                },
            )
            .otherwise(move || {
                view()
                    .flex_row()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(editor::label(move || {
                        if preset.get() == FormPreset::Hourly {
                            tr("Minute", "分钟")
                        } else {
                            tr("Start time", "开始时间")
                        }
                    }))
                    .child(when(
                        move || preset.get() != FormPreset::Hourly,
                        move || {
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    editor::input("automation-hour", || tr("Hour", "小时"))
                                        .w(px(56.0))
                                        .font_family("monospace")
                                        .value(move || schedule.with(|s| s.hour.clone()))
                                        .placeholder("09")
                                        .on_change(move |value: &str| {
                                            schedule.update(|s| s.hour = value.to_owned())
                                        }),
                                )
                                .child(text(":").text_sm())
                        },
                    ))
                    .child(
                        editor::input("automation-minute", || tr("Minute", "分钟"))
                            .w(px(56.0))
                            .font_family("monospace")
                            .value(move || schedule.with(|s| s.minute.clone()))
                            .placeholder("00")
                            .on_change(move |value: &str| {
                                schedule.update(|s| s.minute = value.to_owned())
                            }),
                    )
                    .child(when(
                        move || preset.get() == FormPreset::Weekly,
                        move || weekday_select(schedule),
                    ))
            }),
        )
        .child(
            view()
                .basis(px(220.0))
                .flex_grow(1.0)
                .min_w(px(0.0))
                .gap_1()
                .child(
                    text(move || schedule.with(Schedule::preview))
                        .test_id("automation-schedule-preview")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(when(
                    move || preset.get() == FormPreset::Custom,
                    move || {
                        text(move || {
                            tr(
                                "Five fields: minute hour day month weekday.",
                                "共五段：分钟 小时 日 月 星期。",
                            )
                        })
                        .text_xs()
                        .text_color(move || theme().muted_foreground)
                    },
                )),
        )
}

fn weekday_select(schedule: Signal<Schedule>) -> impl IntoElement {
    let open = signal(false);
    let trigger = select_trigger(
        "automation-weekday",
        SelectTriggerTone::Outlined(SelectSize::Regular),
        true,
        move || open.get(),
        move || weekday_label(schedule.with(|s| s.weekday)),
        None,
        move || theme().foreground,
    );
    view().w(px(146.0)).child(app_select(
        open,
        true,
        move || {
            (0..=6)
                .map(|day| SelectItem::new(day.to_string(), weekday_label(day)))
                .collect()
        },
        move || Some(schedule.with(|s| s.weekday.to_string()).into()),
        move |value| {
            if let Some(day) = value.as_deref().and_then(|v| v.parse::<u8>().ok()) {
                schedule.update(|s| s.weekday = day.min(6));
            }
        },
        |_| {},
        move || Some(tr("Weekday", "星期").into()),
        move || tr("No weekdays available.", "暂无可选星期。"),
        move |entry| {
            let value = entry.value.clone();
            OptionRow::new(
                format!("automation-weekday-option-{value}"),
                entry.title.to_string(),
            )
            .selected(move || schedule.with(|s| s.weekday.to_string() == value.as_ref()))
            .into_element()
        },
        trigger,
    ))
}

pub(super) fn describe_cron(cron: &str) -> String {
    match classify_cron(cron) {
        Ok(SchedulePreset::Hourly { minute: 0 }) => tr("Every hour", "每小时"),
        Ok(SchedulePreset::Hourly { minute }) => {
            if crate::i18n::chinese() {
                format!("每小时第 {minute} 分")
            } else {
                format!("Every hour at minute {minute}")
            }
        }
        Ok(SchedulePreset::Daily { hour, minute }) => {
            format!("{} {hour:02}:{minute:02}", tr("Daily at", "每天"))
        }
        Ok(SchedulePreset::Weekdays { hour, minute }) => {
            format!("{} {hour:02}:{minute:02}", tr("Weekdays at", "工作日"))
        }
        Ok(SchedulePreset::Weekly {
            weekday,
            hour,
            minute,
        }) => {
            if crate::i18n::chinese() {
                format!("每{} {hour:02}:{minute:02}", weekday_label(weekday))
            } else {
                format!("Every {} at {hour:02}:{minute:02}", weekday_label(weekday))
            }
        }
        _ => cron.to_owned(),
    }
}

fn weekday_label(day: u8) -> String {
    match day % 7 {
        0 => tr("Sunday", "周日"),
        1 => tr("Monday", "周一"),
        2 => tr("Tuesday", "周二"),
        3 => tr("Wednesday", "周三"),
        4 => tr("Thursday", "周四"),
        5 => tr("Friday", "周五"),
        _ => tr("Saturday", "周六"),
    }
}

pub(super) fn format_local_ms(ms: u64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(i64::try_from(ms).unwrap_or_default())
        .single()
        .map(|time| time.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

