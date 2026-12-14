package main

import (
	"fmt"
	"os"
	"runtime"
	"sort"
	"strconv"
	"sync"
	"sync/atomic"
	"time"
)

const sampleCount = 10
const warmupTasks = 16

var sink atomic.Uint64

type observation struct {
	endToEnd time.Duration
	taskP50  time.Duration
	taskP95  time.Duration
	taskP99  time.Duration
	taskMax  time.Duration
	alloc    uint64
	heap     uint64
	sys      uint64
	gc       uint32
}

func taskKernel() uint64 {
	value := uint64(0x9e3779b9)
	for i := 0; i < 64; i++ {
		value = value*6364136223846793005 + 1442695040888963407
	}
	return value
}

func runBatch(tasks int) observation {
	runtime.GC()
	var before, after runtime.MemStats
	runtime.ReadMemStats(&before)
	started := time.Now()
	latencies := make([]time.Duration, tasks)
	results := make([]uint64, tasks)
	var wg sync.WaitGroup
	wg.Add(tasks)
	for i := 0; i < tasks; i++ {
		index := i
		go func() {
			taskStarted := time.Now()
			results[index] = taskKernel()
			latencies[index] = time.Since(taskStarted)
			wg.Done()
		}()
	}
	wg.Wait()
	elapsed := time.Since(started)
	runtime.ReadMemStats(&after)
	for _, result := range results {
		if result == 0 {
			panic("task result missing")
		}
		sink.Add(result)
	}
	sort.Slice(latencies, func(i, j int) bool { return latencies[i] < latencies[j] })
	p := func(percent int) time.Duration {
		index := (percent*tasks + 99) / 100
		if index < 1 {
			index = 1
		}
		if index > tasks {
			index = tasks
		}
		return latencies[index-1]
	}
	return observation{
		endToEnd: elapsed,
		taskP50:  p(50), taskP95: p(95), taskP99: p(99),
		taskMax: latencies[tasks-1],
		alloc:   after.TotalAlloc - before.TotalAlloc,
		heap:    after.HeapAlloc, sys: after.Sys, gc: after.NumGC - before.NumGC,
	}
}

func main() {
	if err := run(); err != nil {
		fmt.Fprintf(os.Stderr, "go comparison failed: %v\n", err)
		os.Exit(1)
	}
}

func run() error {
	workers, err := selectedValues([]int{1, 2, 4}, "RUST_GMP_BENCH_WORKERS")
	if err != nil {
		return err
	}
	tasks, err := selectedValues([]int{32, 128, 512}, "RUST_GMP_BENCH_TASKS")
	if err != nil {
		return err
	}
	fmt.Printf("go comparison environment go_version=%q goos=%s goarch=%s gomaxprocs_initial=%d cpus=%d\n",
		runtime.Version(), runtime.GOOS, runtime.GOARCH, runtime.GOMAXPROCS(0), runtime.NumCPU())
	for _, workerCount := range workers {
		runtime.GOMAXPROCS(workerCount)
		for _, taskCount := range tasks {
			runBatch(warmupTasks)
			samples := make([]observation, 0, sampleCount)
			for i := 0; i < sampleCount; i++ {
				s := runBatch(taskCount)
				fmt.Printf("go comparison sample workers=%d tasks=%d index=%d end_to_end_ns=%d ns_per_task=%d tasks_per_second=%.2f task_p50_ns=%d task_p95_ns=%d task_p99_ns=%d task_max_ns=%d alloc_bytes=%d heap_bytes=%d sys_bytes=%d gc_cycles=%d completed=%d\n",
					workerCount, taskCount, i, s.endToEnd.Nanoseconds(), s.endToEnd.Nanoseconds()/int64(taskCount),
					float64(taskCount)/s.endToEnd.Seconds(), s.taskP50.Nanoseconds(), s.taskP95.Nanoseconds(),
					s.taskP99.Nanoseconds(), s.taskMax.Nanoseconds(), s.alloc, s.heap, s.sys, s.gc, taskCount)
				samples = append(samples, s)
			}
			times := make([]int64, len(samples))
			for i, s := range samples {
				times[i] = s.endToEnd.Nanoseconds()
			}
			sort.Slice(times, func(i, j int) bool { return times[i] < times[j] })
			median := times[len(times)/2]
			if len(times)%2 == 0 {
				median = (times[len(times)/2-1] + times[len(times)/2]) / 2
			}
			fmt.Printf("go comparison summary workers=%d tasks=%d samples=%d median_end_to_end_ns=%d median_ns_per_task=%d median_tasks_per_second=%.2f\n",
				workerCount, taskCount, len(samples), median, median/int64(taskCount), float64(taskCount)/(float64(median)/1e9))
		}
	}
	_ = sink.Load()
	return nil
}

func selectedValues(available []int, variable string) ([]int, error) {
	requested, present := os.LookupEnv(variable)
	return selectValues(available, requested, present, variable)
}

func selectValues(available []int, requested string, present bool, variable string) ([]int, error) {
	if !present {
		return available, nil
	}
	value, err := strconv.Atoi(requested)
	if err != nil {
		return nil, fmt.Errorf("%s must be an integer: %w", variable, err)
	}
	if value < 1 {
		return nil, fmt.Errorf("%s must be greater than zero", variable)
	}
	for _, candidate := range available {
		if candidate == value {
			return []int{candidate}, nil
		}
	}
	return nil, fmt.Errorf("%s value %d is not available in this benchmark", variable, value)
}
