package main

import "errors"

var errHomeLocked = errors.New("home directory is already locked")
