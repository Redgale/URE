# Settings for every Bash that you type into. Yours go into ~/.bashrc, which is read after this.
# The directory, and a $ that is red after a command that failed.
PS1='\[\e[1;36m\]\w\[\e[0m\] \[\e[$((31 + ($? == 0)))m\]\$\[\e[0m\] '
HISTSIZE=5000
HISTCONTROL=ignoredups
shopt -s checkwinsize histappend
alias ls='ls --color=auto' ll='ls -l' la='ls -A' grep='grep --color=auto'
