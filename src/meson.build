subdir('ui')

global_conf = configuration_data()
global_conf.set_quoted('APP_ID', application_id)
global_conf.set_quoted('PKGDATADIR', pkgdatadir)
global_conf.set_quoted('PROFILE', profile)
global_conf.set_quoted('VERSION', version + version_suffix)
global_conf.set_quoted('GETTEXT_PACKAGE', gettext_package)
global_conf.set_quoted('LOCALEDIR', localedir)
global_conf.set('TG_API_ID', tg_api_id)
global_conf.set_quoted('TG_API_HASH', tg_api_hash)
config = configure_file(
  input: 'config.rs.in',
  output: 'config.rs',
  configuration: global_conf
)
# Copy the config.rs output to the source directory.
run_command(
  'cp',
  meson.project_build_root() / 'src' / 'config.rs',
  meson.project_source_root() / 'src' / 'config.rs',
  check: true
)

cargo_options = [ '--manifest-path', meson.project_source_root() / 'Cargo.toml' ]
cargo_target_dir = run_command('sh', '-c', 'printf %s "${CARGO_TARGET_DIR:-}"', check: true).stdout().strip()
if cargo_target_dir == ''
  cargo_target_dir = meson.project_build_root() / 'src'
endif
cargo_options += [ '--target-dir', cargo_target_dir ]

if get_option('profile') == 'default'
  cargo_options += [ '--release' ]
  rust_target = 'release'
  message('Building in release mode')
else
  rust_target = 'debug'
  message('Building in debug mode')
endif

cargo_home = run_command('sh', '-c', 'printf %s "${CARGO_HOME:-}"', check: true).stdout().strip()
if cargo_home == ''
  cargo_home = meson.project_build_root() / 'cargo-home'
endif
cargo_env = [ 'CARGO_HOME=' + cargo_home ]

cargo_build_target = run_command('sh', '-c', 'printf %s "${CARGO_BUILD_TARGET:-}"', check: true).stdout().strip()
cargo_target_flag = cargo_build_target != '' ? '--target ' + cargo_build_target : ''
cargo_out_subpath = cargo_build_target != '' ? cargo_build_target / rust_target : rust_target

custom_target(
  'cargo-build',
  build_by_default: true,
  build_always_stale: true,
  output: meson.project_name(),
  console: true,
  install: true,
  install_dir: bindir,
  depends: resources,
  command: [
    'sh', '-c',
    'CARGO_HOME="$1" "$2" build --manifest-path "$3" --target-dir "$4" $5 $6 && cp "$4/$7/$8" "$9"',
    'sh',
    cargo_home,
    cargo.full_path(),
    meson.project_source_root() / 'Cargo.toml',
    cargo_target_dir,
    get_option('profile') == 'default' ? '--release' : '',
    cargo_target_flag,
    cargo_out_subpath,
    meson.project_name(),
    '@OUTPUT@',
  ]
)

manifest_path = meson.project_source_root() / 'Cargo.toml'
test (
  'clippy',
  cargo,
  args: [
    'clippy',
    '--manifest-path=@0@'.format(manifest_path),
    '--target-dir=@0@'.format(cargo_target_dir),
    '--',
    '-D',
    'warnings',
  ],
  env: [
    'CARGO_HOME=@0@'.format(cargo_home),
  ],
  timeout: 300, # Give cargo more time
)
