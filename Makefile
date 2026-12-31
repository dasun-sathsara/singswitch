.PHONY: all check fmt lint test stage-fonts build bundle install uninstall snap clean

BLOOD ?= blood

all: check build

check:
	$(BLOOD) check
	$(BLOOD) lint
	$(BLOOD) test

lint:
	$(BLOOD) lint

test:
	$(BLOOD) test

stage-fonts:
	./scripts/stage-fonts.sh

build: stage-fonts
	mkdir -p target
	$(BLOOD) build singswitch_cli.main --release -o target/singswitch
	$(BLOOD) build singswitch_app.main --release -o target/singswitch-app

bundle: build
	./scripts/bundle-macos.sh

install:
	./scripts/install-macos.sh

uninstall:
	./scripts/uninstall-macos.sh

snap: stage-fonts
	$(BLOOD) run singswitch_app.snap.main -- target/snaps

clean:
	rm -rf target dist .blood
