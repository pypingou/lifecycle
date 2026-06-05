/********************************************************************************
 * Copyright (c) 2026 Contributors to the Eclipse Foundation
 *
 * See the NOTICE file(s) distributed with this work for additional
 * information regarding copyright ownership.
 *
 * This program and the accompanying materials are made available under the
 * terms of the Apache License Version 2.0 which is available at
 * https://www.apache.org/licenses/LICENSE-2.0
 *
 * SPDX-License-Identifier: Apache-2.0
 ********************************************************************************/

#include <score/mw/health/health_monitor.h>
#include <score/mw/lifecycle/lifecycle_client.h>
#include <unistd.h>
#include <atomic>
#include <csignal>
#include <iostream>
#include <thread>

std::atomic<bool> g_exit_requested{false};
std::atomic<bool> g_simulate_hang{false};

void signal_handler(int sig)
{
    if (sig == SIGTERM || sig == SIGINT)
    {
        std::cout << "Received shutdown signal" << std::endl;
        g_exit_requested = true;
    }
    else if (sig == SIGUSR1)
    {
        std::cout << "Received SIGUSR1 - simulating hang" << std::endl;
        g_simulate_hang = true;
    }
}

int main()
{
    // Setup signal handlers
    signal(SIGTERM, signal_handler);
    signal(SIGINT, signal_handler);
    signal(SIGUSR1, signal_handler);

    std::cout << "SCORE systemd supervised application starting" << std::endl;
    std::cout << "PID: " << getpid() << std::endl;

    const char* identifier = getenv("IDENTIFIER");
    if (identifier != nullptr)
    {
        std::cout << "IDENTIFIER: " << identifier << std::endl;
    }
    else
    {
        std::cerr << "WARNING: IDENTIFIER environment variable not set" << std::endl;
    }

    using namespace score::mw::health;

    // Build deadline monitor with 50-150ms deadline
    auto deadline_builder = deadline::DeadlineMonitorBuilder()
                                .add_deadline(DeadlineTag("main_loop"),
                                             TimeRange(std::chrono::milliseconds(50),
                                                      std::chrono::milliseconds(150)));

    // Build health monitor
    auto hm_result = HealthMonitorBuilder()
                         .add_deadline_monitor(MonitorTag("monitor"), std::move(deadline_builder))
                         .with_internal_processing_cycle(std::chrono::milliseconds(50))
                         .with_supervisor_api_cycle(std::chrono::milliseconds(50))
                         .build();

    if (!hm_result.has_value())
    {
        std::cerr << "Failed to build health monitor" << std::endl;
        return 1;
    }

    auto hm = std::move(*hm_result);
    auto deadline_mon_result = hm.get_deadline_monitor(MonitorTag("monitor"));

    if (!deadline_mon_result.has_value())
    {
        std::cerr << "Failed to get deadline monitor" << std::endl;
        return 1;
    }

    auto deadline_mon = std::move(*deadline_mon_result);
    hm.start();

    std::cout << "Health monitor started" << std::endl;

    // Report running state to lifecycle manager (optional)
    score::mw::lifecycle::LifecycleClient{}.ReportExecutionState(score::mw::lifecycle::ExecutionState::kRunning);

    std::cout << "Application running - send SIGUSR1 to simulate hang" << std::endl;

    // Main loop with deadline monitoring
    uint64_t iteration = 0;
    while (!g_exit_requested)
    {
        auto deadline_result = deadline_mon.get_deadline(DeadlineTag("main_loop"));
        if (!deadline_result.has_value())
        {
            std::cerr << "Failed to get deadline" << std::endl;
            break;
        }

        auto deadline = std::move(*deadline_result);
        auto guard_result = deadline.start();

        if (!guard_result.has_value())
        {
            std::cerr << "Failed to start deadline" << std::endl;
            break;
        }

        auto guard = std::move(*guard_result);

        // Simulate work - normally within deadline (100ms)
        if (g_simulate_hang)
        {
            std::cout << "Simulating hang (300ms delay - exceeds 150ms deadline)" << std::endl;
            std::this_thread::sleep_for(std::chrono::milliseconds(300));
        }
        else
        {
            std::this_thread::sleep_for(std::chrono::milliseconds(100));
        }

        iteration++;
        if (iteration % 10 == 0)
        {
            std::cout << "Iteration " << iteration << " completed" << std::endl;
        }

        // Guard automatically stops deadline on destruction
    }

    std::cout << "Application shutting down cleanly" << std::endl;
    return 0;
}
