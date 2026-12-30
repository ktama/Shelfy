//! サインイン時の自動起動（doc/SPECIFICATION.md 第 6.3 節）

use crate::ports::{ExistenceChecker, StartupRegistrar};

/// 自動起動を有効または無効にする。`exe` は、いま動いている実行ファイル。
pub fn set_launch_at_sign_in(
    registrar: &dyn StartupRegistrar,
    files: &dyn ExistenceChecker,
    exe: &str,
    wanted: bool,
) -> Result<(), String> {
    match (registrar.registered(), wanted) {
        // 使える登録があれば、別の場所の Shelfy から保存しても書き換えない
        (Some(path), true) if files.exists(&path) => Ok(()),
        (_, true) => registrar.register(exe),
        (Some(_), false) => registrar.unregister(),
        (None, false) => Ok(()),
    }
}

/// 登録した実行ファイルが無くなっていたら、いまの実行ファイルを登録し直す。
/// 直したら `true` を返す。登録が無ければ何もしない。
pub fn repair_launch_at_sign_in(
    registrar: &dyn StartupRegistrar,
    files: &dyn ExistenceChecker,
    exe: &str,
) -> Result<bool, String> {
    match registrar.registered() {
        Some(path) if !files.exists(&path) => registrar.register(exe).map(|()| true),
        _ => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeExistenceChecker, FakeStartupRegistrar};

    const HERE: &str = r"C:\apps\shelfy.exe";
    const ELSEWHERE: &str = r"D:\old\shelfy.exe";

    #[test]
    fn turning_it_on_and_off_registers_and_unregisters() {
        let registrar = FakeStartupRegistrar::new(None);
        let files = FakeExistenceChecker::with(&[HERE]);

        set_launch_at_sign_in(&registrar, &files, HERE, true).unwrap();
        assert_eq!(registrar.registered().as_deref(), Some(HERE));

        set_launch_at_sign_in(&registrar, &files, HERE, false).unwrap();
        assert_eq!(registrar.registered(), None);
    }

    #[test]
    fn a_working_registration_is_not_taken_over_by_another_copy() {
        let registrar = FakeStartupRegistrar::new(Some(ELSEWHERE));
        let files = FakeExistenceChecker::with(&[HERE, ELSEWHERE]);

        set_launch_at_sign_in(&registrar, &files, HERE, true).unwrap();
        assert_eq!(
            repair_launch_at_sign_in(&registrar, &files, HERE),
            Ok(false)
        );

        assert_eq!(registrar.registered().as_deref(), Some(ELSEWHERE));
    }

    #[test]
    fn a_registration_whose_file_is_gone_moves_to_the_running_copy() {
        let registrar = FakeStartupRegistrar::new(Some(ELSEWHERE));
        let files = FakeExistenceChecker::with(&[HERE]);

        assert_eq!(repair_launch_at_sign_in(&registrar, &files, HERE), Ok(true));

        assert_eq!(registrar.registered().as_deref(), Some(HERE));
    }

    /// 既定は無効。起動しただけで登録を作らない。
    #[test]
    fn repairing_never_turns_it_on() {
        let registrar = FakeStartupRegistrar::new(None);
        let files = FakeExistenceChecker::with(&[HERE]);

        assert_eq!(
            repair_launch_at_sign_in(&registrar, &files, HERE),
            Ok(false)
        );

        assert_eq!(registrar.registered(), None);
    }
}
