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
	if err := fetch(ctx, client, url, &limitedWriter{w: &sums, limit: maxSumsBytes}, nil); err != nil {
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

// fetch streams one GitHub release download into w. It fails when nothing
// arrives for stallTimeout, however long the whole download takes.
func fetch(ctx context.Context, client *http.Client, url string, w io.Writer, progress func(float64)) error {
	ctx, touch, stop := watchStall(ctx)
	defer stop()

	req, err := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
	if err != nil {
		return err
	}
	req.Header.Set("User-Agent", "codeberg-update")

	response, err := client.Do(req)
	if err != nil {
		return stallCause(ctx, err)
	}
	defer response.Body.Close()

	if response.StatusCode != http.StatusOK {
		return fmt.Errorf("%s returned %s", url, response.Status)
	}

	reader := io.Reader(&activityReader{r: response.Body, touch: touch})
	if progress != nil && response.ContentLength > 0 {
		reader = &progressReader{r: reader, total: response.ContentLength, report: progress}
	}

	_, err = io.Copy(w, reader)

	return stallCause(ctx, err)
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

// limitedWriter refuses to write more than limit bytes in total.
type limitedWriter struct {
	w       io.Writer
	limit   int64
	written int64
}

func (l *limitedWriter) Write(data []byte) (int, error) {
	if l.written+int64(len(data)) > l.limit {
		return 0, fmt.Errorf("response exceeds %d bytes", l.limit)
	}

	l.written += int64(len(data))

	return l.w.Write(data)
}
