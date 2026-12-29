# Host display regression checks

The integration harness extracts the lifecycle, launch, gesture and surface handlers from a local checkout. The Android, JNI, renderer and clock stand-ins simulate lifecycle events. These runs cannot establish Android window visibility, hardware timing or panel output. Use the Android workflow for window and frame assertions.

Use a fresh temporary directory with this folder's `rust-checks` subdirectory, Python 3, Rust, rustfmt, Bash and GNU coreutils. Supply two local checkouts. The following commands assume the working directory is that temporary directory and `REPO` is the absolute path of a local clone containing both commits.

```bash
git -C "$REPO" worktree add --detach "$PWD/romgi" 52ed2fa72aec9b96963cb47d0ba57decb19f2009
mkdir -p peer
git -C "$REPO" worktree add --detach "$PWD/peer/beta" e338c8835173d47530d2e54f584aa48bdf30c875
bash rust-checks/stress.sh
python3 rust-checks/final-process.py
```

The base set has 20 tests. The extended set includes those same tests and totals 30. The second script starts 100 pairs of host processes per commit and supplies the earlier process's launch ID to its successor. The old build rejected zero stale requests and this candidate rejected all 100 while retaining the current Presentation. These are controlled synthetic inputs. Both scripts create intermediate source files and binaries in `rust-checks`.
