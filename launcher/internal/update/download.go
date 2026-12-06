package update

import (
	"bufio"
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"io"
	"net/http"
	"os"
	"strings"
)

// maxSumsBytes bounds the checksum list; it names a handful of assets.
const maxSumsBytes = 64 << 10

// expectedSum reads the release's SHA256SUMS and returns the one checksum
// listed for asset, as the installer does.
func expectedSum(ctx context.Context, client *http.Client, url, asset string) (string, error) {
	var sums bytes.Buffer
	if err := fetch(ctx, client, url, &limitedWriter{w: &sums, left: maxSumsBytes}, nil); err != nil {
		return "", err
	}

	found := ""
	scanner := bufio.NewScanner(&sums)
	for scanner.Scan() {
		fields := strings.Fields(scanner.Text())
		if len(fields) != 2 || strings.TrimPrefix(fields[1], "*") != asset {
			continue
		}

		if found != "" {
			return "", fmt.Errorf("checksum listed twice for %s", asset)
		}
		found = strings.ToLower(fields[0])
	}

	if found == "" {
		return "", fmt.Errorf("checksum missing for %s", asset)
	}

	return found, nil
}

// downloadFile saves url to path and returns its SHA-256.
func downloadFile(ctx context.Context, client *http.Client, url, path string, progress func(float64)) (string, error) {
	file, err := os.OpenFile(path, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0o600)
	if err != nil {
		return "", err
	}
	defer file.Close()

	hash := sha256.New()
	if err := fetch(ctx, client, url, io.MultiWriter(file, hash), progress); err != nil {
		return "", err
	}

	if err := file.Close(); err != nil {
		return "", err
	}

	return hex.EncodeToString(hash.Sum(nil)), nil
}

// fetch streams one GitHub release download into w.
func fetch(ctx context.Context, client *http.Client, url string, w io.Writer, progress func(float64)) error {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
	if err != nil {
		return err
	}
	req.Header.Set("User-Agent", "codeberg-update")

	response, err := client.Do(req)
	if err != nil {
		return err
	}
	defer response.Body.Close()

	if response.StatusCode != http.StatusOK {
		return fmt.Errorf("%s returned %s", url, response.Status)
	}

	reader := io.Reader(response.Body)
	if progress != nil && response.ContentLength > 0 {
		reader = &progressReader{r: response.Body, total: response.ContentLength, report: progress}
	}

	_, err = io.Copy(w, reader)

	return err
}

// progressReader reports whole-percent steps so listeners are not flooded.
type progressReader struct {
	r      io.Reader
	total  int64
	read   int64
	step   int64
	report func(float64)
}

func (p *progressReader) Read(buffer []byte) (int, error) {
	n, err := p.r.Read(buffer)
	p.read += int64(n)

	if step := p.read * 100 / p.total; step > p.step {
		p.step = step
		p.report(min(float64(p.read)/float64(p.total), 1))
	}

	return n, err
}

type limitedWriter struct {
	w    io.Writer
	left int64
}

func (l *limitedWriter) Write(data []byte) (int, error) {
	if int64(len(data)) > l.left {
		return 0, fmt.Errorf("response exceeds %d bytes", maxSumsBytes)
	}

	l.left -= int64(len(data))

	return l.w.Write(data)
}
