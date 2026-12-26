#!/usr/bin/env python3
"""Fake git CLI for tests: handles only the commands the branch picker runs.

The app points NSH_GIT_BIN at this script. State lives under `.fake-git/` in
the working directory:
  branches   local branches, one per line (defaults to the current branch)
  status     text printed for `git status` (empty when missing)
  fail       text printed to stderr for `checkout`, exiting 1
The current branch is read and written through `.git/HEAD`.
"""
import os
import sys


def fail(message):
    sys.stderr.write(message + "\n")
    sys.exit(1)


def repo_path(*parts):
    return os.path.join(os.getcwd(), *parts)


def branches_file():
    return repo_path(".fake-git", "branches")


def read_current():
    try:
        with open(repo_path(".git", "HEAD")) as handle:
            head = handle.read().strip()
    except OSError:
        return None
    prefix = "ref: refs/heads/"
    return head[len(prefix):] if head.startswith(prefix) else None


def read_branches():
    try:
        with open(branches_file()) as handle:
            names = [line.strip() for line in handle if line.strip()]
    except OSError:
        names = []
    current = read_current()
    if current and current not in names:
        names.append(current)
    return names


def write_branches(names):
    os.makedirs(os.path.dirname(branches_file()), exist_ok=True)
    with open(branches_file(), "w") as handle:
        handle.write("\n".join(names) + "\n")


def write_current(branch):
    os.makedirs(repo_path(".git"), exist_ok=True)
    with open(repo_path(".git", "HEAD"), "w") as handle:
        handle.write(f"ref: refs/heads/{branch}\n")


def checkout_failure():
    path = repo_path(".fake-git", "fail")
    if os.path.exists(path):
        with open(path) as handle:
            message = handle.read().strip() or "fatal: fake checkout failure"
        fail(message)


args = sys.argv[1:]
if not args:
    fail("fake-git: missing command")
command = args[0]

if command == "for-each-ref":
    for name in read_branches():
        print(name)
elif command == "status":
    path = repo_path(".fake-git", "status")
    if os.path.exists(path):
        sys.stdout.write(open(path).read())
elif command == "checkout":
    checkout_failure()
    if len(args) >= 3 and args[1] == "-b":
        branch = args[2]
        names = read_branches()
        if branch in names:
            fail(f"fatal: a branch named '{branch}' already exists")
        names.append(branch)
        write_branches(names)
        write_current(branch)
    elif len(args) >= 2:
        branch = args[1]
        if branch not in read_branches():
            fail(f"fatal: invalid reference: {branch}")
        write_current(branch)
    else:
        fail("fake-git: checkout needs a branch")
else:
    fail(f"fake-git: unsupported command {command}")
