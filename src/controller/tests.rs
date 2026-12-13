//! Uji inti transaksi: tiap aturan BRD yang terlihat di layar punya satu uji.

use std::time::{Duration, Instant};

use super::*;
use crate::config::TerminalConfig;
use crate::controller::prepaid::{BillDisplay, ExitReceipt, QrisDisplay};
use crate::defs::PanelTone;
use crate::domain::{LaneStatus, VehicleKind};
use crate::ledger::Tariff;
use crate::nett::prepaid::PrepaidCommand;

const READY: LaneStatus = LaneStatus {
    loop_detected: true,
    gate_ready: true,
};
const CLOSED_READY: LaneStatus = LaneStatus {
    loop_detected: true,
    gate_ready: false,
};
const EMPTY: LaneStatus = LaneStatus {
    loop_detected: false,
    gate_ready: false,
};

fn config_in() -> TerminalConfig {
    TerminalConfig::default()
}

fn config_out() -> TerminalConfig {
    TerminalConfig {
        is_gate_out: true,
        ..TerminalConfig::default()
    }
}

fn clock() -> Clock {
    Clock {
        now: Instant::now(),
        unix: 1_764_000_000,
    }
}

fn later(clock: &Clock, seconds: f32) -> Clock {
    Clock {
        now: clock.now + Duration::from_secs_f32(seconds),
        ..*clock
    }
}

fn new_controller(config: TerminalConfig, mode: Mode) -> Controller {
    Controller::new(config, mode, Tariff::default())
}

/// Kendaraan tiba: layar "memeriksa" dengan permintaan baca berjalan.
fn checking(config: TerminalConfig, mode: Mode) -> (Controller, Clock) {
    let mut controller = new_controller(config, mode);
    let clock = clock();
    controller.handle(Event::LaneObserved(EMPTY), &clock);
    controller.handle(Event::LaneObserved(READY), &clock);
    (controller, clock)
}

/// Siap menerima transaksi baru: kendaraan tiba, transaksinya dibatalkan
/// (mis. petugas menekan reset), lajur tetap terisi dan siap.
fn idle(config: TerminalConfig, mode: Mode) -> (Controller, Clock) {
    let (mut controller, clock) = checking(config, mode);
    controller.handle(Event::Reset, &clock);
    (controller, clock)
}

fn receipt(doc_no: u64, total: i64) -> ExitReceipt {
    ExitReceipt {
        doc_no,
        grand_total: total,
        duration: Some("02 jam 15 menit".into()),
        product_name: Some("Mobil".into()),
        vehicle_number: Some("B 1234 ABC".into()),
        card_number: Some("0140 8821 6395".into()),
        ..ExitReceipt::default()
    }
}

fn bill(doc_no: u64, total: i64) -> BillDisplay {
    BillDisplay {
        doc_no: Some(doc_no),
        total: Some(total),
        duration: Some("01 jam 15 menit".into()),
        ..BillDisplay::default()
    }
}

#[test]
fn bill_and_qris_never_open_gate() {
    let (mut controller, clock) = idle(config_out(), Mode::Operational);
    let reaction = controller.handle(Event::Bill(bill(12, 5_000)), &clock);
    assert!(!reaction.outcomes.contains(&Outcome::OpenGate));
    assert!(matches!(controller.view, View::Bill { .. }));
    let reaction = controller.handle(
        Event::QrisReady(QrisDisplay {
            qr_text: "000201".into(),
            total: Some(5_000),
            doc_no: Some(12),
            ..QrisDisplay::default()
        }),
        &clock,
    );
    assert!(
        !reaction.outcomes.contains(&Outcome::OpenGate),
        "BR-06: QRIS bukan izin keluar"
    );
    assert!(!controller.want_auto_print());
}

#[test]
fn exit_approval_opens_gate_only_when_gate_is_ready() {
    let (mut controller, clock) = idle(config_out(), Mode::Operational);
    controller.handle(Event::Bill(bill(12, 5_000)), &clock);
    let reaction = controller.handle(Event::ExitApproved(receipt(12, 5_000)), &clock);
    assert!(reaction.outcomes.contains(&Outcome::OpenGate));
    assert!(matches!(controller.view, View::Paid(_)));
    assert_eq!(controller.receipt_rows()[0].1, "02 jam 15 menit");
    assert_eq!(controller.receipt_rows()[1].1, "0140 8821 6395");
    assert_eq!(controller.receipt_rows()[2].1, "Mobil");
    assert_eq!(controller.receipt_rows()[3].1, "B 1234 ABC");

    let mut not_ready = new_controller(config_out(), Mode::Operational);
    not_ready.handle(Event::LaneObserved(CLOSED_READY), &clock);
    not_ready.handle(Event::Bill(bill(13, 5_000)), &clock);
    let reaction = not_ready.handle(Event::ExitApproved(receipt(13, 5_000)), &clock);
    assert!(
        !reaction.outcomes.contains(&Outcome::OpenGate),
        "BR-07: gerbang harus masih siap"
    );
    assert!(matches!(not_ready.view, View::Failure { .. }));
}

#[test]
fn results_without_a_request_are_ignored() {
    let (mut controller, clock) = idle(config_in(), Mode::Operational);
    let reaction = controller.handle(
        Event::CheckInApproved {
            card_number: Some("1".into()),
            product_name: None,
            is_card: true,
        },
        &clock,
    );
    assert!(!reaction.outcomes.contains(&Outcome::OpenGate));
    assert!(reaction.message.is_some());
    assert_eq!(controller.view, View::Idle);
}

#[test]
fn lane_arrival_starts_reading_and_greets() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    let clock = clock();
    let reaction = controller.handle(Event::LaneObserved(READY), &clock);
    assert!(matches!(
        reaction.commands[0],
        PrepaidCommand::InStart { .. }
    ));
    assert_eq!(reaction.audio, vec![Cue::WelcomeIn]);
    assert!(matches!(controller.view, View::Checking { .. }));

    let mut out = new_controller(config_out(), Mode::Operational);
    let reaction = out.handle(Event::LaneObserved(READY), &clock);
    assert!(matches!(
        reaction.commands[0],
        PrepaidCommand::OutStart { .. }
    ));
    assert_eq!(reaction.audio, vec![Cue::WelcomeOut]);

    let mut closed = new_controller(config_in(), Mode::Operational);
    let reaction = closed.handle(Event::LaneObserved(CLOSED_READY), &clock);
    assert!(
        reaction.commands.is_empty(),
        "gerbang belum siap: belum memulai pembacaan"
    );
}

#[test]
fn card_without_vehicle_is_refused() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    let reaction = controller.handle(Event::CardScanned("014088216395".into()), &clock());
    assert!(reaction.commands.is_empty());
    assert!(matches!(&controller.view, View::Failure { code } if code == "211"));
}

#[test]
fn card_scan_sends_a_single_check_in_request() {
    let (mut controller, clock) = idle(config_in(), Mode::Operational);
    let reaction = controller.handle(Event::CardScanned("0140 8821 6395".into()), &clock);
    assert!(matches!(
        reaction.commands[0],
        PrepaidCommand::InStart { .. }
    ));
    assert!(matches!(controller.view, View::Checking { .. }));
    assert_eq!(
        controller.current_code.as_deref(),
        Some("KARTU:014088216395")
    );
    let reaction = controller.handle(Event::CardScanned("999".into()), &clock);
    assert!(
        reaction.commands.is_empty(),
        "satu permintaan aktif pada satu waktu"
    );
}

#[test]
fn leaving_lane_stops_reader_and_clears_payment() {
    let (mut controller, clock) = idle(config_out(), Mode::Operational);
    controller.handle(Event::Bill(bill(5, 3_000)), &clock);
    let reaction = controller.handle(Event::LaneObserved(EMPTY), &clock);
    assert!(reaction.outcomes.contains(&Outcome::StopReading));
    assert!(
        matches!(&reaction.commands[0], PrepaidCommand::StopRead { lane } if !lane.loop_detected)
    );
    assert_eq!(controller.view, View::Idle);
}

#[test]
fn approved_check_in_opens_gate_and_says_thanks() {
    let (mut controller, clock) = checking(config_in(), Mode::Operational);
    let reaction = controller.handle(
        Event::CheckInApproved {
            card_number: Some("0140 8821 6395".into()),
            product_name: None,
            is_card: true,
        },
        &clock,
    );
    assert!(reaction.outcomes.contains(&Outcome::OpenGate));
    assert_eq!(reaction.audio, vec![Cue::Thanks]);
    assert!(
        matches!(&controller.view, View::Success { card: Some(card) } if card == "0140 8821 6395")
    );
    assert!(reaction
        .commands
        .iter()
        .any(|command| matches!(command, PrepaidCommand::StopRead { .. })));
    assert_eq!(controller.copy().title, "SILAKAN MASUK");
}

#[test]
fn rejection_stops_reading_and_schedules_retry() {
    let (mut controller, clock) = checking(config_out(), Mode::Operational);
    let reaction = controller.handle(
        Event::Rejected {
            code: "804F".into(),
            message: "SALDO TIDAK CUKUP".into(),
        },
        &clock,
    );
    assert!(reaction.audio.contains(&Cue::ErrorBalance));
    assert!(matches!(&controller.view, View::Failure { code } if code == "804F"));
    assert_eq!(controller.copy().tone, PanelTone::Danger);
    assert!(reaction
        .commands
        .iter()
        .any(|command| matches!(command, PrepaidCommand::StopRead { .. })));
    let retry = controller.next_retry.expect("jeda ulang");
    assert!(retry > clock.now);
}

#[test]
fn controller_does_not_create_local_read_timeout() {
    let (mut controller, clock) = checking(config_in(), Mode::Operational);
    assert!(controller.approval_due.is_none());
    let reaction = controller.poll(&Clock {
        now: clock.now + Duration::from_secs(120),
        ..clock
    });
    assert!(
        reaction.message.is_none(),
        "poll tanpa response tidak menampilkan message"
    );
    assert!(
        !reaction
            .commands
            .iter()
            .any(|command| matches!(command, PrepaidCommand::StopRead { .. })),
        "timeout tidak mengirim stopReadCard ke PC"
    );
    assert!(reaction.outcomes.is_empty());
    assert!(matches!(controller.view, View::Checking { .. }));
    assert!(controller.next_retry.is_none());
}

#[test]
fn print_reference_is_consumed_once() {
    let mut controller = new_controller(config_out(), Mode::Operational);
    controller.last_receipt = Some(ReceiptView {
        total: 3_000,
        doc_no: Some(3),
        ..ReceiptView::default()
    });
    let clock = clock();
    let first = controller.handle(Event::TouchPressed, &clock);
    assert_eq!(first.outcomes, vec![Outcome::Print]);
    assert!(
        controller.last_receipt.is_none(),
        "BR-08: referensi dikosongkan"
    );
    controller.handle(
        Event::PrinterFinished {
            ok: true,
            error: None,
        },
        &clock,
    );
    let second = controller.handle(Event::TouchPressed, &clock);
    assert!(
        second.outcomes.is_empty(),
        "struk yang sama tidak dicetak dua kali"
    );
}

#[test]
fn auto_print_is_taken_only_for_a_paid_receipt() {
    let (mut controller, clock) = idle(config_out(), Mode::Operational);
    controller.handle(Event::Bill(bill(8, 3_000)), &clock);
    controller.handle(Event::ExitApproved(receipt(8, 3_000)), &clock);
    assert!(controller.want_auto_print());
    let taken = controller.take_last_receipt().expect("struk untuk dicetak");
    assert_eq!(taken.doc_no, Some(8));
    assert!(!controller.want_auto_print());
    assert!(controller.take_last_receipt().is_none());
}

#[test]
fn automatic_print_can_be_disabled() {
    let config = TerminalConfig {
        print_after: false,
        ..config_out()
    };
    let (mut controller, clock) = idle(config, Mode::Operational);
    controller.handle(Event::Bill(bill(9, 3_000)), &clock);
    let reaction = controller.handle(Event::ExitApproved(receipt(9, 3_000)), &clock);
    let _ = reaction;
    assert!(
        matches!(controller.view, View::Paid(_)),
        "view={:?}",
        controller.view
    );
    assert!(!controller.want_auto_print(), "cetak otomatis dimatikan");
    assert!(
        controller.last_receipt.is_some(),
        "struk tetap dapat dicetak lewat sensor"
    );
}

#[test]
fn qris_confirmation_stops_card_reader_first() {
    let (mut controller, clock) = idle(config_out(), Mode::Operational);
    controller.handle(Event::Bill(bill(5, 3_000)), &clock);
    let reaction = controller.handle(
        Event::QrisPaid {
            qr_code: "000201".into(),
            amount: Some(3_000),
            transaction_id: Some("T-1".into()),
        },
        &clock,
    );
    assert!(matches!(
        reaction.commands[0],
        PrepaidCommand::StopRead { .. }
    ));
    assert!(matches!(
        reaction.commands[1],
        PrepaidCommand::ConfirmQris { .. }
    ));
    assert!(!reaction.outcomes.contains(&Outcome::OpenGate));
    assert!(matches!(
        controller.view,
        View::Checking {
            what: Checking::Payment
        }
    ));
}

#[test]
fn vehicle_change_sends_product_id() {
    let (mut controller, clock) = idle(config_in(), Mode::Operational);
    let reaction = controller.handle(Event::VehicleSelected(VehicleKind::Bus), &clock);
    assert_eq!(
        reaction.commands,
        vec![PrepaidCommand::ProductChanged {
            parking_product_id: "MKP-MBL-008".into()
        }]
    );
    controller.handle(Event::VehicleSelected(VehicleKind::Car), &clock);
    assert_eq!(controller.product(), "MKP-MBL-006");
    controller.handle(Event::VehicleSelected(VehicleKind::Motorcycle), &clock);
    assert_eq!(controller.product(), "MKP-MBL");
}

#[test]
fn blocked_card_type_rejected() {
    let config = TerminalConfig {
        card_type_blocked: vec!["02".into()],
        ..config_in()
    };
    let (mut controller, clock) = idle(config, Mode::Operational);
    let reaction = controller.handle(Event::CardScanned("02|014088216395".into()), &clock);
    assert!(reaction.commands.is_empty());
    assert!(matches!(&controller.view, View::Failure { code } if code == "804D"));
}

#[test]
fn ticket_button_creates_zero_bill_session() {
    let (mut controller, clock) = idle(config_in(), Mode::Simulator);
    let reaction = controller.handle(Event::TicketPressed, &clock);
    assert!(
        reaction.outcomes.contains(&Outcome::OpenGate),
        "BR-04: tiket langsung mengizinkan masuk"
    );
    assert!(matches!(controller.view, View::Paid(_)));
    assert_eq!(controller.simulator().open_count(), 1);
    assert_eq!(
        controller.receipt().map(|receipt| receipt.total),
        Some(0),
        "tagihan tiket nol"
    );
}

#[test]
fn unknown_ticket_shows_data_not_found() {
    let (mut controller, clock) = idle(config_out(), Mode::Simulator);
    controller.handle(
        Event::CardScanned("TIKET-0000000001.1764000000".into()),
        &clock,
    );
    let reaction = controller.poll(&later(&clock, 1.5));
    assert!(reaction.audio.contains(&Cue::ErrorNotFound));
    assert!(matches!(&controller.view, View::Failure { code } if code == "0001"));
    assert!(!reaction.outcomes.contains(&Outcome::OpenGate));
}

#[test]
fn qris_expiry_returns_to_idle() {
    let config = TerminalConfig {
        qris_expiry_seconds: 5,
        ..config_out()
    };
    let (mut controller, clock) = idle(config, Mode::Operational);
    controller.handle(Event::Bill(bill(1, 1_000)), &clock);
    let reaction = controller.poll(&later(&clock, 6.0));
    assert!(reaction.outcomes.contains(&Outcome::StopReading));
    assert_eq!(controller.view, View::Idle);
}

#[test]
fn receipt_returns_to_idle_after_linger() {
    let (mut controller, clock) = checking(config_out(), Mode::Operational);
    controller.handle(Event::ExitApproved(receipt(4, 2_000)), &clock);
    assert!(matches!(controller.view, View::Paid(_)));
    let reaction = controller.poll(&later(&clock, RECEIPT_LINGER.as_secs_f32() + 1.0));
    assert_eq!(controller.view, View::Idle);
    assert!(!reaction.outcomes.contains(&Outcome::OpenGate));
}

#[test]
fn failure_view_stays_until_retry_or_leave() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    let clock = clock();
    let reaction = controller.handle(Event::CardScanned("999".into()), &clock);
    let _ = reaction;
    assert!(matches!(controller.view, View::Failure { .. }));
    // Lebih dari 5 detik kemudian, tampilan kegagalan tetap terlihat.
    let reaction = controller.poll(&later(&clock, 5.0));
    assert!(reaction.outcomes.is_empty(), "tidak ada stop diam-diam");
    assert!(
        matches!(controller.view, View::Failure { .. }),
        "pesan bertahan untuk pengendara"
    );
    // Kartu baru saat pesan tampil tetap disaring.
    let reaction = controller.handle(
        Event::CardScanned("014088216395".into()),
        &later(&clock, 6.0),
    );
    assert!(
        reaction.commands.is_empty(),
        "kartu tidak diproses sebelum jeda selesai"
    );
    // Jeda ulang berakhir: layar kembali menerima.
    let reaction = controller.poll(&later(&clock, 10.0));
    let _ = reaction;
    assert_eq!(
        controller.view,
        View::Failure { code: "211".into() },
        "pesan tetap hingga pengendara mengulang"
    );
}

#[test]
fn copies_match_design() {
    let controller = new_controller(config_in(), Mode::Operational);
    let copy = controller.copy();
    assert_eq!(copy.category, "PETUNJUK");
    assert_eq!(copy.title, "TEMPEL KARTU");
    assert_eq!(copy.title2, Some("ATAU TEKAN TOMBOL"));
    assert_eq!(copy.hint, "Tunggu palang terbuka sebelum maju.");
    assert_eq!(controller.action_label(), Some("AMBIL TIKET"));

    let controller = new_controller(config_out(), Mode::Operational);
    let copy = controller.copy();
    assert_eq!(copy.category, "TIKET PARKIR");
    assert_eq!(copy.title2, Some("UNTUK MEMBAYAR"));
    assert_eq!(controller.action_label(), Some("PINDAI TIKET"));

    let (mut controller, _) = checking(config_in(), Mode::Operational);
    assert_eq!(controller.copy().category, "MEMERIKSA AKSES");
    assert_eq!(controller.copy().title, "MOHON TUNGGU");
    assert_eq!(controller.copy().tone, PanelTone::Warning);
    controller.view = View::Success { card: None };
    assert_eq!(controller.copy().title, "SILAKAN MASUK");
    assert_eq!(
        controller.copy().note,
        Some("Simpan tiket atau kartu Anda hingga keluar.")
    );
    controller.view = View::Failure {
        code: "8004".into(),
    };
    assert_eq!(controller.copy().title, "KARTU TIDAK TERBACA");
    assert_eq!(controller.action_label(), Some("TEMPEL ULANG KARTU"));
}

#[test]
fn helpers_format_like_design() {
    assert_eq!(format_duration(135), "02 jam 15 menit");
    assert_eq!(format_duration(45), "45 menit");
    assert_eq!(format_card(Some("014088216395")), "0140 8821 6395");
    assert_eq!(format_card(None), "-");
    assert_eq!(rupiah(100_000), "Rp. 100.000,-");
    assert_eq!(rupiah(0), "Rp. 0,-");
    assert_eq!(normalize_card("TYPE| 0140 8821 6395 "), "014088216395");
}

#[test]
fn help_never_changes_transaction_state() {
    let (mut controller, clock) = idle(config_out(), Mode::Operational);
    controller.handle(Event::Bill(bill(1, 100)), &clock);
    let reaction = controller.handle(Event::Help, &clock);
    assert!(reaction.message.is_some());
    assert!(matches!(controller.view, View::Bill { .. }));
}

#[test]
fn out_scan_before_gate_ready_waits_for_lane() {
    let mut controller = new_controller(config_out(), Mode::Operational);
    let clock = clock();
    controller.handle(Event::LaneObserved(CLOSED_READY), &clock);
    let reaction = controller.handle(
        Event::CardScanned("TIKET-1234567890.1764000000".into()),
        &clock,
    );
    assert!(reaction.commands.is_empty());
    assert!(controller.scanner.ticket_scanned.is_some());
    let reaction = controller.handle(Event::LaneObserved(READY), &clock);
    assert!(matches!(
        reaction.commands[0],
        PrepaidCommand::TicketInquiry { .. }
    ));
}

#[test]
fn zero_bill_exit_is_confirmed_without_a_request() {
    let (mut controller, clock) = idle(config_out(), Mode::Operational);
    controller.handle(Event::Bill(bill(7, 0)), &clock);
    let reaction = controller.handle(Event::ExitApproved(receipt(7, 0)), &clock);
    assert!(
        reaction.outcomes.contains(&Outcome::OpenGate),
        "BRD: tagihan nol langsung dikonfirmasi"
    );
}

#[test]
fn print_again_returns_to_receipt() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    controller.view = View::Paid(ReceiptView {
        total: 2_000,
        doc_no: Some(2),
        ..ReceiptView::default()
    });
    controller.last_receipt = Some(ReceiptView {
        total: 2_000,
        doc_no: Some(2),
        ..ReceiptView::default()
    });
    let reaction = controller.handle(Event::PrintAgain, &clock());
    assert_eq!(reaction.outcomes, vec![Outcome::Print]);
    controller.handle(
        Event::PrinterFinished {
            ok: true,
            error: None,
        },
        &clock(),
    );
    assert!(matches!(controller.view, View::Paid(_)));
}

#[test]
fn pcsc_checkin_result_mirror_updates_failure_page_with_server_message() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    controller.apply_checkin_result(
        false,
        Some("6013500439625238".into()),
        "400".into(),
        "Kartu tidak terdaftar".into(),
    );
    assert!(matches!(&controller.view, View::Failure { code } if code == "400"));
    assert_eq!(
        controller.last_message.as_deref(),
        Some("Kartu tidak terdaftar")
    );
}

#[test]
fn pcsc_checkin_result_mirror_updates_success_page() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    controller.apply_checkin_result(
        true,
        Some("6013500439625238".into()),
        String::new(),
        "OK".into(),
    );
    assert!(
        matches!(&controller.view, View::Success { card } if card.as_deref() == Some("6013500439625238"))
    );
}

#[test]
fn checkin_success_plays_success_sound() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    let reaction = controller.handle(
        Event::CheckinResult {
            ok: true,
            card_number: Some("6013500439625238".into()),
            balance: None,
            code: String::new(),
            message: "OK".into(),
        },
        &clock(),
    );
    assert_eq!(reaction.audio, vec![Cue::TicketPrinted]);
}

#[test]
fn lane_transition_rejects_when_gate_open_or_vehicle_absent() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    let clock = clock();
    let open = LaneStatus {
        loop_detected: true,
        gate_ready: false,
    };
    let reaction = controller.handle(Event::LaneObserved(open), &clock);
    assert_eq!(reaction.message.as_deref(), Some("Palang terbuka"));
    assert!(
        reaction.commands.is_empty(),
        "kartu tidak boleh diproses saat palang terbuka"
    );

    let mut idle_controller = new_controller(config_in(), Mode::Operational);
    let empty = LaneStatus {
        loop_detected: false,
        gate_ready: true,
    };
    let reaction = idle_controller.handle(Event::LaneObserved(empty), &clock);
    assert_eq!(
        reaction.message.as_deref(),
        Some("Kendaraan tidak terdeteksi")
    );
}

#[test]
fn lane_transition_welcomes_when_loop_and_gate_are_ready() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    let base = clock();
    let reaction = controller.handle(Event::LaneObserved(READY), &base);
    assert!(
        reaction.message.is_none(),
        "sambutan tidak menampilkan toast"
    );
    assert_eq!(reaction.audio, vec![Cue::WelcomeIn]);

    let repeated = controller.poll(&Clock {
        now: base.now + WELCOME_REPEAT,
        ..base
    });
    assert_eq!(repeated.audio, vec![Cue::WelcomeIn]);
}

#[test]
fn success_rearms_when_loop_and_gate_are_ready_again() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    let clock = clock();
    controller.handle(Event::LaneObserved(READY), &clock);
    controller.apply_checkin_result(
        true,
        Some("6013500439625238".into()),
        String::new(),
        "OK".into(),
    );
    assert!(matches!(controller.view, View::Success { .. }));

    // Palang terbuka: transaksi selesai, belum ada kendaraan baru.
    controller.handle(Event::LaneObserved(CLOSED_READY), &clock);
    // Palang tutup dengan loop masih ON: mulai lagi dari sambutan.
    let reaction = controller.handle(Event::LaneObserved(READY), &clock);
    assert!(reaction.message.is_none());
    assert_eq!(reaction.audio, vec![Cue::WelcomeIn]);
    assert!(!matches!(controller.view, View::Success { .. }));
    assert!(matches!(
        reaction.commands[0],
        PrepaidCommand::InStart { .. }
    ));
}

#[test]
fn mirrored_lane_returns_success_page_to_idle_when_gate_closes_with_loop_on() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    controller.apply_checkin_result(
        true,
        Some("6013500439625238".into()),
        String::new(),
        "OK".into(),
    );
    assert!(matches!(controller.view, View::Success { .. }));

    // Palang terbuka dilaporkan runtime.
    assert_eq!(
        controller.mirror_lane(CLOSED_READY).as_deref(),
        Some("Palang terbuka")
    );
    assert!(matches!(controller.view, View::Success { .. }));

    // Palang tutup, loop masih terdeteksi: halaman kembali ke awal.
    let message = controller.mirror_lane(READY);
    assert!(message.is_none(), "sambutan tidak menampilkan toast");
    assert_eq!(controller.view, View::Idle);
    assert!(controller.transaction_idle());
}

#[test]
fn card_blocked_sets_failure_page_without_processing() {
    let mut controller = new_controller(config_in(), Mode::Operational);
    let clock = clock();
    controller.handle(Event::LaneObserved(CLOSED_READY), &clock);
    let reaction = controller.handle(Event::CardScanned("014088216395".into()), &clock);
    assert!(matches!(&controller.view, View::Failure { code } if code == "GATE01"));
    assert_eq!(
        controller.last_message.as_deref(),
        Some("Palang masih terbuka. Tunggu hingga palang tertutup.")
    );
    assert!(reaction.commands.is_empty(), "kartu tidak boleh diproses");
    assert_eq!(
        reaction.audio,
        vec![Cue::GateStillOpen],
        "putar suara palang masih terbuka"
    );
    assert_eq!(controller.copy().title, "PALANG MASIH TERBUKA");
}
