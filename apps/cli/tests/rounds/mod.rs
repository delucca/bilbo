use bilbo_cli::console::settings::Settings;
use bilbo_cli::remember::disk::Disk;
use bilbo_cli::remember::follows::Round;
use bilbo_entries::kind::Kind;

/// What a pass takes under no rule of `exclude`.
pub fn round<'a>(settings: &'a Settings, kinds: &'a [Box<dyn Kind>]) -> Round<'a> {
    Round {
        follows: &settings.follow.value,
        kinds,
        rules: &bilbo_entries::exclude::NONE,
        labelled: &bilbo_cli::labelled,
        files: &Disk,
        defaults: false,
    }
}
