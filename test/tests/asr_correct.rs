use sofadec_core::AsrCorrection;
use sofadec_platform_linux::asr::correct::TextCorrector;

fn rule(from: &str, to: &str) -> AsrCorrection {
    AsrCorrection {
        from: from.to_string(),
        to: to.to_string(),
    }
}

#[test]
fn empty_or_blank_rules_are_noop() {
    let corrector = TextCorrector::new(&[rule("", "x"), rule("  ", "y"), rule("复制", "  ")]);
    assert!(corrector.is_noop());
    assert_eq!(corrector.apply("复制没有问题"), "复制没有问题");
}

#[test]
fn chinese_rule_fixes_homophone_variants_in_sentence() {
    let corrector = TextCorrector::new(&[rule("复制没有问题", "复测没有问题")]);
    assert_eq!(
        corrector.apply("复制没有问题后，请确认是否发布0.4.2。"),
        "复测没有问题后，请确认是否发布0.4.2。"
    );
    assert_eq!(
        corrector.apply("付制没有问题，附制没有问题。"),
        "复测没有问题，复测没有问题。"
    );
    assert_eq!(
        corrector.apply("复测没有问题后发布。"),
        "复测没有问题后发布。"
    );
    assert_eq!(
        corrector.apply("请复制一下这段文字。"),
        "请复制一下这段文字。"
    );
}

#[test]
fn chinese_rule_matches_target_pronunciation_too() {
    let corrector = TextCorrector::new(&[rule("复制没有问题", "复测没有问题")]);
    assert_eq!(corrector.apply("复制没有问题"), "复测没有问题");
    assert_eq!(corrector.apply("复测没有问题"), "复测没有问题");
}

#[test]
fn pinyin_rule_with_and_without_tones() {
    let with_tones = TextCorrector::new(&[rule("fu4 zhi4", "复制")]);
    assert_eq!(with_tones.apply("请fuzhi一下"), "请fuzhi一下");
    assert_eq!(with_tones.apply("请复制一下"), "请复制一下");
    assert_eq!(with_tones.apply("请付制一下"), "请复制一下");

    let no_tones = TextCorrector::new(&[rule("fu4ce", "复测")]);
    assert_eq!(no_tones.apply("复测通过"), "复测通过");
    assert_eq!(no_tones.apply("付测通过"), "复测通过");
    assert_eq!(no_tones.apply("复述通过"), "复述通过");

    let umlaut = TextCorrector::new(&[rule("lv3 xing2", "旅行")]);
    assert_eq!(umlaut.apply("我们去旅行吧"), "我们去旅行吧");
    assert_eq!(umlaut.apply("我们去履行吧"), "我们去旅行吧");
}

#[test]
fn polyphonic_words_use_lexicon_pronunciation() {
    let corrector = TextCorrector::new(&[
        rule("chang2 sha1", "长沙"),
        rule("chong2 qing4", "重庆"),
        rule("yin1 yue4", "音乐"),
    ]);
    assert_eq!(corrector.apply("从长沙到重庆听音悦"), "从长沙到重庆听音乐");
    assert_eq!(corrector.apply("长与重"), "长与重");
}

#[test]
fn longer_phrase_wins_over_shorter_prefix() {
    let corrector =
        TextCorrector::new(&[rule("复制", "拷贝"), rule("复制没有问题", "复测没有问题")]);
    assert_eq!(corrector.apply("复制没有问题"), "复测没有问题");
    assert_eq!(corrector.apply("复制文件"), "拷贝文件");
}

#[test]
fn pinyin_rules_do_not_cross_non_cjk_boundaries() {
    let corrector = TextCorrector::new(&[rule("fu4 zhi4", "复制")]);
    assert_eq!(corrector.apply("复制"), "复制");
    assert_eq!(corrector.apply("复,制"), "复,制");
    assert_eq!(corrector.apply("复 制"), "复 制");
}

#[test]
fn ascii_literal_rules_are_case_insensitive() {
    let corrector = TextCorrector::new(&[rule("sofa deck", "SofaDeck")]);
    assert_eq!(
        corrector.apply("I use SOFA DECK and sofa deck daily."),
        "I use SofaDeck and SofaDeck daily."
    );
}

#[test]
fn invalid_pinyin_falls_back_to_literal_match() {
    let corrector = TextCorrector::new(&[rule("open mexia", "OpenMexia")]);
    assert_eq!(corrector.apply("open MEXIA"), "OpenMexia");
}
