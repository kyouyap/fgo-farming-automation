//! Single-confirmation bridge, no implicit approval or repetition.
use clap::Parser;
#[derive(Parser)]
#[command(about = "周回外の確認画面を照合。既定は読取のみ。未確定時は結果だけを照合")]
struct Cli {
    yaml: std::path::PathBuf,
    #[arg(long, help = "確認済みの操作を1回だけ送信するための照合値")]
    approve_once: Option<String>,
    #[arg(long, conflicts_with="approve_once", value_parser=clap::value_parser!(u8).range(2..=100), help="確認操作の上限。指定だけでは読み取りのみ")]
    batch_limit: Option<u8>,
    #[arg(
        long,
        requires = "batch_limit",
        help = "回数と設定を確認した連続処理専用の照合値"
    )]
    approve_batch: Option<String>,
    #[arg(long, conflicts_with_all=["approve_once","approve_batch","batch_limit"],help="未確定なら結果画面を照合、確定済みなら台帳の累計を表示")]
    check_result: bool,
    #[arg(
        long,
        requires = "check_result",
        help = "再接続後に再照合した結果を、別ウィンドウでの確認値を指定して確定。入力なし"
    )]
    accept_relocation: Option<String>,
    #[arg(
        long,
        conflicts_with_all = ["approve_once", "approve_batch", "batch_limit", "check_result"],
        help = "標準入力のYAMLと参照画像を検証。画像はYAML引数のディレクトリを基準に読む"
    )]
    validate_stdin: bool,
    #[arg(long, conflicts_with_all=["validate_stdin","approve_once","approve_batch","batch_limit","check_result","set_skill_goals"],help="標準入力の設定でスキル一覧を2回照合。読み取りのみ")]
    read_skills: bool,
    #[arg(long, conflicts_with_all=["validate_stdin","approve_once","approve_batch","batch_limit","check_result"],help="標準入力の設定のスキル目標だけをJSONで差し替え、検証して出力")]
    set_skill_goals: Option<String>,
    #[arg(long, value_name="JSON", conflicts_with_all=["validate_stdin","approve_once","approve_batch","batch_limit","check_result","read_skills","set_skill_goals"],help="標準入力のプレゼント受取の設定に、本家の金種火の上限（max_stack・max_total、複数品目は gold_item）を反映し、検証して出力")]
    set_gift_limits: Option<String>,
    #[arg(long, conflicts_with_all=["validate_stdin","approve_once","approve_batch","batch_limit","check_result","read_skills","set_skill_goals","set_gift_limits"],help="未確定の記録を表示。端末には接続しない")]
    show_pending: bool,
    #[arg(long, value_name="RECEIPT", conflicts_with_all=["validate_stdin","approve_once","approve_batch","batch_limit","check_result","read_skills","set_skill_goals","set_gift_limits","show_pending"],help="結果画面が残っていない未確定の記録を、ゲーム内を確認した後に閉じる。予約した予算は使用済みのまま。端末には接続しない")]
    close_pending: Option<String>,
}
fn main() -> anyhow::Result<()> {
    let args = Cli::parse();
    if args.validate_stdin
        || args.read_skills
        || args.set_skill_goals.is_some()
        || args.set_gift_limits.is_some()
    {
        use std::io::Read;
        let mut data = Vec::new();
        std::io::stdin().lock().read_to_end(&mut data)?;
        if let Some(update) = &args.set_gift_limits {
            println!(
                "{}",
                fgo::actions::operation::gift_limits(&args.yaml, &data, update)?
            );
            return Ok(());
        }
        if args.read_skills || args.set_skill_goals.is_some() {
            println!(
                "{}",
                fgo::actions::operation::skill_editor(
                    &args.yaml,
                    &data,
                    args.set_skill_goals.as_deref()
                )?
            );
            return Ok(());
        }
        fgo::actions::operation::validate(&args.yaml, &data)?;
        println!("YAMLと参照画像を検証しました。");
        return Ok(());
    }
    if args.show_pending || args.close_pending.is_some() {
        println!(
            "{}",
            fgo::actions::operation::pending(&args.yaml, args.close_pending.as_deref())?
        );
        return Ok(());
    }
    println!(
        "{}",
        fgo::actions::operation::run(
            &args.yaml,
            args.approve_once.or(args.approve_batch).as_deref(),
            args.batch_limit.unwrap_or(1),
            args.check_result,
            args.accept_relocation.as_deref()
        )?
    );
    Ok(())
}
