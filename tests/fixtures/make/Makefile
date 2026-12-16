# A project that uses most of what Makefiles use. run.sh prints the same on Linux and in URE.
SHELL := /bin/sh
OBJ := $(patsubst src/%.c,build/%.o,$(sort $(wildcard src/*.c)))
NAME ?= default
STAMP := $(shell echo from-shell; exit 3)
CODE := $(.SHELLSTATUS)
define GREET
@echo "greet $(1)"
@echo "again $(1)"
endef
ifeq ($(NAME),other)
EXTRA = other
else ifdef NAME
EXTRA = normal
endif

.PHONY: all info clean jobs fails keep sub greet stdin
all: build/app
build/app: $(OBJ) ; cat $^ > $@
build/%.o: src/%.c src/common.h | build
	@echo "compile $<"
	@cat src/common.h $< > $@
build: ; mkdir -p $@
info:
	@echo '$(NAME) $(EXTRA) $(STAMP) $(CODE) $(words $(OBJ)) $(notdir $(OBJ)) $(MAKELEVEL)'
	@echo '$(foreach x,a b,<$(x)>) $(if $(filter b,a b),yes,no) $(subst a,A,banana) $(firstword $(MAKE_VERSION))'
	@for i in 1 2 3; do \
	  echo "line $$i"; \
	done
greet: ; $(call GREET,you)
sub:
	$(MAKE) -C sub NAME=$(NAME)
fails:
	-@false
	@exit 4
	@echo never
keep: k1 k2
k1: ; @false
k2: ; @echo "k2 still runs"
jobs: j1 j2 j3 j4
j1 j2 j3 j4: ; @sleep 0.$(subst j,,$@); echo "$@ done"
stdin: ; @cat
clean: ; rm -rf build
-include missing.mk
